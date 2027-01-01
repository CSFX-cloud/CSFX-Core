<script lang="ts">
    import { REGEXP_ONLY_DIGITS } from "bits-ui";
    import CodeInput from "$lib/components/auth/code-input.svelte";
    import PasswordInput from "$lib/components/auth/password-input.svelte";
    import SettingsPage from "$lib/components/settings/settings-page.svelte";
    import SettingsSection from "$lib/components/settings/settings-section.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import Switch from "$lib/components/shell/switch.svelte";
    import Spinner from "$lib/components/ui/spinner/spinner.svelte";
    import { auth } from "$lib/auth/store.svelte";
    import {
        changeEmail,
        changeGravatarEmail,
        changePassword,
        gravatarUrl,
        setup2FA,
        enable2FA,
        disable2FA,
    } from "$lib/auth/api";
    import { createClipboard } from "$lib/utils/clipboard.svelte";
    import { toast } from "svelte-sonner";

    let email = $state(auth.user?.email ?? "");
    let emailSaving = $state(false);
    let emailPassword = $state("");

    let gravatarEmail = $state(auth.user?.gravatar_email ?? "");
    let gravatarSaving = $state(false);
    let avatarPreview = $state<string | null>(null);

    const gravatarChanged = $derived(gravatarEmail.trim() !== (auth.user?.gravatar_email ?? ""));

    $effect(() => {
        const source = auth.user?.gravatar_email;
        if (!source) {
            avatarPreview = null;
            return;
        }
        gravatarUrl(source, 96).then((url) => (avatarPreview = url));
    });

    let oldPassword = $state("");
    let newPassword = $state("");
    let confirmPassword = $state("");
    let passwordSaving = $state(false);

    let twoFactorStep = $state<"idle" | "authorizing" | "enrolling" | "recovery" | "disabling">("idle");
    let twoFactorPassword = $state("");
    let qrCode = $state("");
    let otpValue = $state("");
    let recoveryCodes = $state<string[]>([]);
    const clipboard = createClipboard();
    let twoFactorBusy = $state(false);

    const OTP_LENGTH = 6;
    const disableCodeEntered = $derived(otpValue.trim() !== "");

    const emailChanged = $derived(email.trim() !== "" && email !== (auth.user?.email ?? ""));
    const passwordValid = $derived(newPassword.length >= 8 && newPassword === confirmPassword);

    async function saveEmail() {
        if (!emailChanged) return;
        emailSaving = true;
        try {
            await changeEmail(email.trim(), emailPassword);
            emailPassword = "";
            auth.setUser({ ...auth.user!, email: email.trim() });
            toast.success("Email updated");
        } catch {
            toast.error("Failed to update email");
        } finally {
            emailSaving = false;
        }
    }

    async function saveGravatarEmail() {
        if (!gravatarChanged) return;
        gravatarSaving = true;
        try {
            const trimmed = gravatarEmail.trim();
            await changeGravatarEmail(trimmed === "" ? null : trimmed);
            auth.setUser({ ...auth.user!, gravatar_email: trimmed === "" ? null : trimmed });
            toast.success("Gravatar updated");
        } catch {
            toast.error("Failed to update gravatar");
        } finally {
            gravatarSaving = false;
        }
    }

    async function savePassword() {
        if (!passwordValid) return;
        passwordSaving = true;
        try {
            await changePassword(oldPassword, newPassword);
            oldPassword = "";
            newPassword = "";
            confirmPassword = "";
            toast.success("Password updated");
        } catch {
            toast.error("Failed to update password", { description: "Check your current password" });
        } finally {
            passwordSaving = false;
        }
    }

    async function toggleTwoFactor(next: boolean) {
        if (next) {
            twoFactorStep = "authorizing";
            twoFactorPassword = "";
        } else {
            twoFactorStep = "disabling";
            otpValue = "";
        }
    }

    async function startEnrollment() {
        if (!twoFactorPassword) return;
        twoFactorBusy = true;
        try {
            const response = await setup2FA(twoFactorPassword);
            qrCode = response.qr_code;
            twoFactorStep = "enrolling";
            twoFactorPassword = "";
        } catch {
            toast.error("Failed to start 2FA setup", { description: "Check your current password" });
        } finally {
            twoFactorBusy = false;
        }
    }

    async function confirmEnable() {
        if (otpValue.length !== OTP_LENGTH) return;
        twoFactorBusy = true;
        try {
            recoveryCodes = (await enable2FA(otpValue)).recovery_codes;
            auth.setUser({ ...auth.user!, two_factor_enabled: true });
            twoFactorStep = "recovery";
            otpValue = "";
            toast.success("Two-factor authentication enabled");
        } catch {
            toast.error("Invalid code");
            otpValue = "";
        } finally {
            twoFactorBusy = false;
        }
    }

    async function confirmDisable() {
        if (!disableCodeEntered) return;
        twoFactorBusy = true;
        try {
            await disable2FA(otpValue.trim());
            auth.setUser({ ...auth.user!, two_factor_enabled: false });
            twoFactorStep = "idle";
            otpValue = "";
            toast.success("Two-factor authentication disabled");
        } catch {
            toast.error("Invalid code");
            otpValue = "";
        } finally {
            twoFactorBusy = false;
        }
    }

    function cancelTwoFactorStep() {
        twoFactorStep = "idle";
        otpValue = "";
        twoFactorPassword = "";
        qrCode = "";
        recoveryCodes = [];
    }
</script>

{#snippet enrollPanel()}
    <div style="display: grid; gap: 16px">
        <p class="st-note">Scan the QR code with your authenticator app, then enter the code.</p>
        {#if qrCode}
            <img class="st-qr" src="data:image/png;base64,{qrCode}" alt="2FA QR code" />
        {/if}
        <CodeInput bind:value={otpValue} length={OTP_LENGTH} groupSize={3} pattern={REGEXP_ONLY_DIGITS} label="Authenticator code" />
        <div class="db-actions">
            <button class="cx-btn cx-btn--primary cx-btn--sm " type="button" disabled={otpValue.length !== OTP_LENGTH || twoFactorBusy} aria-busy={twoFactorBusy} onclick={confirmEnable}>
                {#if twoFactorBusy}<Spinner />{:else}Confirm{/if}
            </button>
            <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={cancelTwoFactorStep}>Cancel</button>
        </div>
    </div>
{/snippet}

<SettingsPage title="Account" description="Your profile and how you sign in.">
    <SettingsSection id="st-profile" title="Profile" description="Shown to other administrators of this cluster.">
        <div class="st-profile">
            <span class="st-avatar" aria-hidden="true">
                {#if avatarPreview}<img src={avatarPreview} alt="" />{:else}{(auth.user?.username ?? "??").slice(0, 2).toUpperCase()}{/if}
            </span>
            <div style="display: grid; gap: 16px; min-width: 0">
                <div class="cx-field">
                    <label class="cx-label" for="st-grav">Gravatar email</label>
                    <div class="st-row">
                        <input class="cx-input" id="st-grav" type="email" placeholder="you@example.com" aria-describedby="st-grav-hint" bind:value={gravatarEmail} />
                        <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" style="height: 44px" disabled={!gravatarChanged || gravatarSaving} onclick={saveGravatarEmail}>
                            {#if gravatarSaving}<Spinner />{:else}Save{/if}
                        </button>
                    </div>
                    <p class="cx-hint" id="st-grav-hint">
                        The avatar is loaded from <a class="cx-link" href="https://gravatar.com/profile" target="_blank" rel="noreferrer">gravatar.com</a>. Leave empty to keep initials.
                    </p>
                </div>
                <div class="cx-field">
                    <label class="cx-label" for="st-user">Username</label>
                    <input class="cx-input st-ro" id="st-user" type="text" value={auth.user?.username ?? ""} readonly aria-describedby="st-user-hint" />
                    <p class="cx-hint" id="st-user-hint">Set during setup. It can't be changed.</p>
                </div>
                <div class="cx-field">
                    <label class="cx-label" for="st-mail">Email</label>
                    <div class="st-row">
                        <input class="cx-input" id="st-mail" type="email" autocomplete="email" placeholder="you@example.com" bind:value={email} />
                        <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" style="height: 44px" disabled={!emailChanged || !emailPassword || emailSaving} onclick={saveEmail}>
                            {#if emailSaving}<Spinner />{:else}Save{/if}
                        </button>
                    </div>
                </div>
                {#if emailChanged}
                    <div class="cx-field">
                        <label class="cx-label" for="st-mail-pw">Current password</label>
                        <PasswordInput id="st-mail-pw" autocomplete="current-password" bind:value={emailPassword} />
                    </div>
                {/if}
            </div>
        </div>
    </SettingsSection>

    <SettingsSection id="st-pw" title="Password" description="Use one you don't use anywhere else.">
        <form
            style="display: grid; gap: 16px"
            onsubmit={(event) => {
                event.preventDefault();
                savePassword();
            }}
        >
            <div class="cx-field">
                <label class="cx-label" for="st-cur">Current password</label>
                <PasswordInput id="st-cur" autocomplete="current-password" bind:value={oldPassword} />
            </div>
            <div style="display: grid; grid-template-columns: repeat(auto-fit, minmax(240px, 1fr)); gap: 16px">
                <div class="cx-field">
                    <label class="cx-label" for="st-new">New password</label>
                    <PasswordInput id="st-new" autocomplete="new-password" bind:value={newPassword} />
                </div>
                <div class="cx-field">
                    <label class="cx-label" for="st-conf">Confirm new password</label>
                    <PasswordInput id="st-conf" autocomplete="new-password" bind:value={confirmPassword} />
                </div>
            </div>
            <div>
                <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" disabled={!passwordValid || passwordSaving} aria-busy={passwordSaving}>
                    {#if passwordSaving}<Spinner />{:else}Update password{/if}
                </button>
            </div>
        </form>
    </SettingsSection>

    <SettingsSection id="st-2fa" title="Two-factor authentication" description="Ask for a code from an authenticator app at every sign-in.">
        <div class="st-split">
            <StatusIndicator tone={auth.user?.two_factor_enabled ? "success" : "warning"} label={auth.user?.two_factor_enabled ? "Enabled" : "Not enabled"} />
            <Switch
                checked={auth.user?.two_factor_enabled ?? false}
                label="Two-factor authentication"
                disabled={twoFactorBusy || twoFactorStep !== "idle"}
                onchange={toggleTwoFactor}
            />
        </div>
        {#if twoFactorStep === "authorizing"}
            <form
                style="display: grid; gap: 16px"
                onsubmit={(event) => {
                    event.preventDefault();
                    startEnrollment();
                }}
            >
                <div class="cx-field">
                    <label class="cx-label" for="st-2fa-pw">Current password</label>
                    <PasswordInput id="st-2fa-pw" autocomplete="current-password" bind:value={twoFactorPassword} />
                </div>
                <div class="db-actions">
                    <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" disabled={!twoFactorPassword || twoFactorBusy} aria-busy={twoFactorBusy}>
                        {#if twoFactorBusy}<Spinner />{:else}Continue{/if}
                    </button>
                    <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={cancelTwoFactorStep}>Cancel</button>
                </div>
            </form>
        {:else if twoFactorStep === "enrolling"}
            {@render enrollPanel()}
        {:else if twoFactorStep === "recovery"}
            <div style="display: grid; gap: 16px">
                <p class="st-note">Store these recovery codes offline. Each one replaces the authenticator once, and they are shown only now.</p>
                <p class="cx-mono" style="white-space: pre-line">{recoveryCodes.join("\n")}</p>
                <div class="db-actions">
                    <button class="cx-btn cx-btn--primary cx-btn--sm" type="button" onclick={cancelTwoFactorStep}>I stored the codes</button>
                    <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={() => clipboard.copy(recoveryCodes.join("\n"), "recovery")}>
                        {clipboard.copiedKey === "recovery" ? "Copied" : "Copy"}
                    </button>
                </div>
            </div>
        {:else if twoFactorStep === "disabling"}
            <form
                style="display: grid; gap: 16px"
                onsubmit={(event) => {
                    event.preventDefault();
                    confirmDisable();
                }}
            >
                <div class="cx-field">
                    <label class="cx-label" for="st-2fa-off">Authenticator or recovery code</label>
                    <input class="cx-input" id="st-2fa-off" autocomplete="one-time-code" bind:value={otpValue} />
                </div>
                <div class="db-actions">
                    <button class="cx-btn cx-btn--primary cx-btn--sm nd-danger" type="submit" disabled={!disableCodeEntered || twoFactorBusy} aria-busy={twoFactorBusy}>
                        {#if twoFactorBusy}<Spinner />{:else}Disable{/if}
                    </button>
                    <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={cancelTwoFactorStep}>Cancel</button>
                </div>
            </form>
        {/if}
    </SettingsSection>
</SettingsPage>

<script lang="ts">
    import Icon from "@iconify/svelte";
    import { auth } from "$lib/auth/store.svelte";
    import { PROVIDER_PRESETS, type ProviderPreset } from "./identity-provider-presets";
    import {
        createIdentityProvider,
        listGroupMappings,
        replaceGroupMappings,
        updateIdentityProvider,
        type GroupMapping,
        type IdentityProvider,
        type IdentityProviderInput,
    } from "$lib/api/identity-providers";
    import type { Role } from "$lib/api/roles";
    import { Plus, Trash2 } from "@lucide/svelte";
    import CopyableId from "$lib/components/design-system/copyable-id.svelte";
    import SideDrawer from "$lib/components/shell/side-drawer.svelte";
    import Switch from "$lib/components/shell/switch.svelte";

    const SLUG_PATTERN = /^[a-z0-9-]{1,40}$/;

    let { roles, onSaved }: { roles: Role[]; onSaved: () => Promise<void> } = $props();

    let visible = $state(false);
    let editing = $state<IdentityProvider | null>(null);
    let slug = $state("");
    let displayName = $state("");
    let issuerUrl = $state("");
    let clientId = $state("");
    let clientSecret = $state("");
    let scopes = $state("openid profile email");
    let usernameClaim = $state("preferred_username");
    let emailClaim = $state("email");
    let groupsClaim = $state("groups");
    let defaultRoleId = $state("");
    let autoProvision = $state(true);
    let enabled = $state(true);
    let mappings = $state<GroupMapping[]>([]);
    let saving = $state(false);
    let error = $state<string | null>(null);
    let step = $state<"pick" | "form">("pick");
    let preset = $state<ProviderPreset | null>(null);

    const redirectUri = $derived(
        editing?.redirect_uri ??
            `${typeof location === "undefined" ? "" : location.origin}/api/auth/oidc/${slug || "<slug>"}/callback`,
    );

    const valid = $derived(
        displayName.trim() !== "" &&
            issuerUrl.trim() !== "" &&
            clientId.trim() !== "" &&
            (editing !== null || (SLUG_PATTERN.test(slug) && clientSecret !== "")) &&
            mappings.every((mapping) => mapping.external_group.trim() !== "" && mapping.role_id !== ""),
    );

    function reset(provider: IdentityProvider | null) {
        editing = provider;
        slug = provider?.slug ?? "";
        displayName = provider?.display_name ?? "";
        issuerUrl = provider?.issuer_url ?? "";
        clientId = provider?.client_id ?? "";
        clientSecret = "";
        scopes = provider?.scopes ?? "openid profile email";
        usernameClaim = provider?.username_claim ?? "preferred_username";
        emailClaim = provider?.email_claim ?? "email";
        groupsClaim = provider?.groups_claim ?? "groups";
        defaultRoleId = provider?.default_role_id ?? "";
        autoProvision = provider?.auto_provision ?? true;
        enabled = provider?.enabled ?? true;
        mappings = [];
        error = null;
        preset = null;
        step = provider ? "form" : "pick";
    }

    function choose(selected: ProviderPreset) {
        preset = selected;
        slug = selected.slug;
        displayName = selected.id === "generic" ? "" : selected.label;
        scopes = selected.scopes;
        usernameClaim = selected.usernameClaim;
        groupsClaim = selected.groupsClaim;
        step = "form";
    }

    export async function open(provider: IdentityProvider | null) {
        reset(provider);
        visible = true;
        if (provider && auth.user) {
            try {
                mappings = await listGroupMappings(provider.id);
            } catch (e) {
                error = e instanceof Error ? e.message : "Failed to load group mappings";
            }
        }
    }

    function buildInput(): IdentityProviderInput {
        return {
            display_name: displayName.trim(),
            issuer_url: issuerUrl.trim(),
            client_id: clientId.trim(),
            client_secret: clientSecret === "" ? undefined : clientSecret,
            scopes: scopes.trim(),
            username_claim: usernameClaim.trim(),
            email_claim: emailClaim.trim(),
            groups_claim: groupsClaim.trim(),
            default_role_id: defaultRoleId === "" ? null : defaultRoleId,
            auto_provision: autoProvision,
            enabled,
        };
    }

    async function save() {
        if (!valid) return;
        saving = true;
        error = null;
        try {
            const input = buildInput();
            const saved = editing
                ? await updateIdentityProvider(editing.id, input)
                : await createIdentityProvider(slug, input);
            await replaceGroupMappings(saved.id,
                mappings.map((mapping) => ({ ...mapping, external_group: mapping.external_group.trim() })),
            );
            visible = false;
            await onSaved();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to save identity provider";
        } finally {
            saving = false;
        }
    }

    function close() {
        visible = false;
        error = null;
    }

    function addMapping() {
        mappings.push({ external_group: "", role_id: roles[0]?.id ?? "", priority: 0 });
    }

    function removeMapping(index: number) {
        mappings.splice(index, 1);
    }
</script>

<SideDrawer
    open={visible}
    title={editing ? "Edit identity provider" : preset ? `Set up ${preset.label}` : "Add identity provider"}
    subtitle={editing?.slug ?? (step === "pick" ? "Choose an OpenID Connect provider" : preset?.slug)}
    wide
    onclose={close}
>
    {#snippet footer()}
        {#if error}<p class="cx-hint cx-hint--error" style="margin-right: auto">{error}</p>{/if}
        {#if step === "form" && !editing}
            <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" style="margin-right: auto" onclick={() => (step = "pick")}>Back</button>
        {/if}
        <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={close}>Cancel</button>
        {#if step === "form"}
            <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" form="idp-form" disabled={saving || !valid} aria-busy={saving}>
                {saving ? "Saving" : editing ? "Save changes" : "Add provider"}
            </button>
        {/if}
    {/snippet}

    {#if step === "pick"}
        <div class="cx-choice-grid st-presets">
            {#each PROVIDER_PRESETS as option (option.id)}
                <button class="cx-choice" type="button" onclick={() => choose(option)}>
                    <Icon icon={option.icon} width={28} height={28} color={option.iconColor} />
                    <div><h3>{option.label}</h3><p>{option.id === "generic" ? "Any OpenID Connect service" : "OpenID Connect"}</p></div>
                </button>
            {/each}
        </div>
    {:else}
        <form
            id="idp-form"
            class="md__fields"
            onsubmit={(event) => {
                event.preventDefault();
                save();
            }}
        >
            {#if preset}
                <div class="st-note st-split" style="justify-content: flex-start">
                    <Icon icon={preset.icon} width={20} height={20} color={preset.iconColor} />
                    <span>{preset.hint}</span>
                </div>
            {/if}

            <div class="st-grid">
                <div class="cx-field">
                    <label class="cx-label" for="idp-name">Display name</label>
                    <input class="cx-input" id="idp-name" placeholder="Authentik" bind:value={displayName} />
                </div>
                <div class="cx-field">
                    <label class="cx-label" for="idp-slug">Slug</label>
                    <input class="cx-input cx-mono" id="idp-slug" placeholder="authentik" bind:value={slug} disabled={editing !== null} />
                </div>
                <div class="cx-field st-span">
                    <label class="cx-label" for="idp-issuer">Issuer URL</label>
                    <input class="cx-input cx-mono" id="idp-issuer" placeholder={preset?.issuerPlaceholder ?? "https://idp.example.com"} bind:value={issuerUrl} />
                </div>
                <div class="cx-field">
                    <label class="cx-label" for="idp-client-id">Client ID</label>
                    <input class="cx-input cx-mono" id="idp-client-id" bind:value={clientId} />
                </div>
                <div class="cx-field">
                    <label class="cx-label" for="idp-client-secret">Client secret</label>
                    <input class="cx-input cx-mono" id="idp-client-secret" type="password" autocomplete="off" placeholder={editing ? "Unchanged" : ""} bind:value={clientSecret} />
                </div>
                <div class="cx-field st-span">
                    <span class="cx-label">Redirect URI</span>
                    <CopyableId id={redirectUri} label="Copy redirect URI" />
                    <p class="cx-hint">Enter this address in your identity provider.</p>
                </div>
            </div>

            <h3 class="st-subhead">Claims</h3>
            <div class="st-grid">
                <div class="cx-field st-span">
                    <label class="cx-label" for="idp-scopes">Scopes</label>
                    <input class="cx-input cx-mono" id="idp-scopes" bind:value={scopes} />
                </div>
                <div class="cx-field">
                    <label class="cx-label" for="idp-username-claim">Username claim</label>
                    <input class="cx-input cx-mono" id="idp-username-claim" bind:value={usernameClaim} />
                </div>
                <div class="cx-field">
                    <label class="cx-label" for="idp-email-claim">Email claim</label>
                    <input class="cx-input cx-mono" id="idp-email-claim" bind:value={emailClaim} />
                </div>
                <div class="cx-field">
                    <label class="cx-label" for="idp-groups-claim">Groups claim</label>
                    <input class="cx-input cx-mono" id="idp-groups-claim" bind:value={groupsClaim} />
                </div>
            </div>

            <h3 class="st-subhead">Access</h3>
            <div class="cx-field">
                <label class="cx-label" for="idp-default-role">Default role when no group matches</label>
                <select class="cx-input" id="idp-default-role" bind:value={defaultRoleId}>
                    <option value="">None, deny sign-in</option>
                    {#each roles as role (role.id)}<option value={role.id}>{role.name}</option>{/each}
                </select>
            </div>
            <div class="st-note st-split">
                <span>Create users on first sign-in</span>
                <Switch checked={autoProvision} label="Create users on first sign-in" onchange={(value) => (autoProvision = value)} />
            </div>
            <div class="st-note st-split">
                <span>Enabled on the login page</span>
                <Switch checked={enabled} label="Enabled" onchange={(value) => (enabled = value)} />
            </div>

            <div class="st-split">
                <h3 class="st-subhead">Group mappings</h3>
                <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={addMapping} disabled={roles.length === 0}><Plus class="cx-i" aria-hidden="true" />Add mapping</button>
            </div>
            {#each mappings as mapping, index (index)}
                <div class="st-mapping">
                    <input class="cx-input cx-mono" placeholder="Group name" aria-label="External group" bind:value={mapping.external_group} />
                    <select class="cx-input" aria-label="Role" bind:value={mapping.role_id}>
                        {#each roles as role (role.id)}<option value={role.id}>{role.name}</option>{/each}
                    </select>
                    <input class="cx-input" type="number" aria-label="Priority" title="Priority, highest wins" bind:value={mapping.priority} />
                    <button class="cx-icon-btn cx-icon-btn--sm" type="button" aria-label="Remove mapping" title="Remove mapping" onclick={() => removeMapping(index)}><Trash2 class="cx-i" aria-hidden="true" /></button>
                </div>
            {:else}
                <p class="cx-hint">No mappings. Members of unmapped groups get the default role.</p>
            {/each}
        </form>
    {/if}
</SideDrawer>

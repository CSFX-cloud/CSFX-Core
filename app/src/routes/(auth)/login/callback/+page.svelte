<script lang="ts">
    import { onMount } from "svelte";
    import { goto } from "$app/navigation";
    import { page } from "$app/state";
    import { exchangeSsoCode } from "$lib/auth/api";
    import Spinner from "$lib/components/ui/spinner/spinner.svelte";

    onMount(async () => {
        const code = page.url.searchParams.get("code");
        if (!code) {
            goto("/login?sso_error=invalid_state");
            return;
        }
        try {
            await exchangeSsoCode(code);
            goto("/", { invalidateAll: true });
        } catch {
            goto("/login?sso_error=invalid_state");
        }
    });
</script>

<div class="su-pane">
    <h1 class="cx-headline cx-auth__title">Signing you in.</h1>
    <p class="su-status"><Spinner /> Completing single sign-on with your identity provider.</p>
</div>

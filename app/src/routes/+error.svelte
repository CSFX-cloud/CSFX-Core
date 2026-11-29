<script lang="ts">
    import "@fontsource-variable/inter/index.css";
    import "$lib/styles/csfx-design-system.css";
    import "$lib/styles/csfx-error.css";
    import { page } from "$app/state";
    import { ArrowLeft, LogIn, RotateCw } from "@lucide/svelte";
    import { errorContent } from "$lib/components/error/error-content";
    import { loginUrl } from "$lib/auth/next-path";

    const content = $derived(errorContent(page.status));
    const Icon = $derived(content.icon);
</script>

<svelte:head><title>{page.status} - csfx.cloud</title></svelte:head>

<div class="cx-root">
    <main class="er-page">
        <section class="cx-card er-card" aria-labelledby="er-title">
            <span class="er-icon"><Icon size={24} aria-hidden="true" /></span>
            <p class="er-status">{page.status}</p>
            <h1 class="er-title" id="er-title">{content.title}</h1>
            <p class="er-text">{content.description}</p>
            {#if page.error?.requestId}<p class="cx-hint">Request ID {page.error.requestId}</p>{/if}
            <div class="er-actions">
                {#if content.needsLogin}
                    <a class="cx-btn cx-btn--primary cx-btn--sm" href={loginUrl(page.url.pathname + page.url.search)}><LogIn size={14} aria-hidden="true" />Sign in</a>
                {:else}
                    <a class="cx-btn cx-btn--primary cx-btn--sm" href="/"><ArrowLeft size={14} aria-hidden="true" />Back to overview</a>
                    {#if page.status >= 500}
                        <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" onclick={() => location.reload()}><RotateCw size={14} aria-hidden="true" />Reload</button>
                    {/if}
                {/if}
            </div>
        </section>
    </main>
</div>

<script lang="ts">
    import "@fontsource-variable/inter/index.css";
    import "$lib/styles/csfx-design-system.css";
    import "$lib/styles/csfx-setup.css";
    import "$lib/styles/csfx-error.css";
    import { page } from "$app/state";
    import { ArrowLeft, LogIn, RotateCw } from "@lucide/svelte";
    import { errorContent } from "$lib/components/error/error-content";
    import { loginUrl } from "$lib/auth/next-path";

    const content = $derived(errorContent(page.status));
</script>

<svelte:head><title>{page.status} - csfx.cloud</title></svelte:head>

<div class="cx-root er-root" style="--er-tone: var(--{content.tone})">
    <header class="cx-nav er-nav">
        <a class="cx-wordmark" href="/">
            <img class="cx-wordmark__logo" src="/logo/logo-csfx.svg" alt="" />
            csfx.cloud
        </a>
    </header>
    <main class="er-main">
        <section class="er-hero" aria-labelledby="er-title">
            <p class="er-code" aria-hidden="true">{page.status}</p>
            <div class="er-body">
                <div class="er-copy">
                    <h1 class="er-title" id="er-title">{content.title}</h1>
                    <p class="er-text">{content.description}</p>
                    {#if page.error?.requestId}<p class="cx-hint">Request ID {page.error.requestId}</p>{/if}
                    <div class="er-actions">
                        {#if content.needsLogin}
                            <a class="cx-btn cx-btn--primary" href={loginUrl(page.url.pathname + page.url.search)}><LogIn class="cx-i" aria-hidden="true" />Sign in</a>
                        {:else}
                            <a class="cx-btn cx-btn--primary" href="/"><ArrowLeft class="cx-i" aria-hidden="true" />Back to overview</a>
                            {#if page.status >= 500}
                                <button class="cx-btn cx-btn--secondary" type="button" onclick={() => location.reload()}><RotateCw class="cx-i" aria-hidden="true" />Reload</button>
                            {/if}
                        {/if}
                    </div>
                </div>
            </div>
        </section>
    </main>
</div>

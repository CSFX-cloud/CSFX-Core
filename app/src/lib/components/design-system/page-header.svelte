<script lang="ts">
    import type { Snippet } from "svelte";
    import { hideBreadcrumb } from "$lib/components/shell/breadcrumb.svelte";

    type Props = {
        kind?: string;
        title: string;
        label?: string;
        description?: string | null;
        icon?: Snippet;
        status?: Snippet;
        actions?: Snippet;
        meta?: Snippet;
        children?: Snippet;
    };

    let { kind, title, label = kind ? `${kind} ${title}` : title, description, icon, status, actions, meta, children }: Props = $props();

    hideBreadcrumb();
</script>

<section class="cx-page-header" aria-label={label}>
    <div class="cx-page-header__row">
        <div class="cx-page-header__title">
            {#if icon}<span class="cx-page-header__icon" aria-hidden="true">{@render icon()}</span>{/if}
            <div>
                {#if kind}<p class="cx-page-header__kind">{kind}</p>{/if}
                <div class="cx-page-header__title-row">
                    <h1>{title}</h1>
                    {@render status?.()}
                </div>
                {#if description}<p class="cx-page-header__desc">{description}</p>{/if}
            </div>
        </div>
        {#if actions}<div class="db-actions">{@render actions()}</div>{/if}
    </div>
    {#if meta}<div class="cx-page-header__meta">{@render meta()}</div>{/if}
    {@render children?.()}
</section>

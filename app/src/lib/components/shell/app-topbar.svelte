<script lang="ts">
    import { onMount } from "svelte";
    import { page } from "$app/state";
    import { auth } from "$lib/auth/store.svelte";
    import { notifications } from "$lib/components/shell/notifications.svelte";
    import { Bell, CircleHelp } from "@lucide/svelte";
    import ContextSwitcher from "$lib/components/shell/context-switcher.svelte";
    import { NOTIFICATIONS_NAV, findSection } from "$lib/components/shell/navigation";

    const REFRESH_INTERVAL_MS = 60_000;

    const section = $derived(findSection(page.url.pathname));
    const label = $derived(notifications.openCount ? `Notifications, ${notifications.openCount} open` : "Notifications");

    onMount(() => {
        const refresh = () => auth.user && notifications.refresh();
        refresh();
        const timer = setInterval(refresh, REFRESH_INTERVAL_MS);
        return () => clearInterval(timer);
    });
</script>

<header class="cx-topbar">
    <ContextSwitcher />
    <div class="cx-topbar__actions">
        <a class="cx-icon-btn cx-icon-btn--sm nt-bell" href={NOTIFICATIONS_NAV.href} aria-label={label} aria-current={section === NOTIFICATIONS_NAV ? "page" : undefined}>
            <Bell class="cx-i" aria-hidden="true" fill={notifications.openCount ? "currentColor" : "none"} />
            {#if notifications.openCount}<span class="nt-count" aria-hidden="true">{notifications.openCount > 99 ? "99+" : notifications.openCount}</span>{/if}
        </a>
        <button class="cx-icon-btn cx-icon-btn--sm" type="button" aria-label="Help center" title="Help center">
            <CircleHelp class="cx-i" aria-hidden="true" />
        </button>
    </div>
</header>

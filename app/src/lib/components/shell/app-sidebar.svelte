<script lang="ts">
    import { logout } from "$lib/auth/api";
    import { page } from "$app/state";
    import { ArrowUpCircle, LogOut, Search } from "@lucide/svelte";
    import { getReleases, getUpdateStatus, type ReleaseEntry } from "$lib/api/system";
    import { auth } from "$lib/auth/store.svelte";
    import { commandPalette } from "$lib/components/command-palette/command-palette-store.svelte.js";
    import RgIcon from "$lib/components/rg-icon.svelte";
    import { favorites } from "$lib/components/shell/favorites.svelte";
    import { FAVORITES_ENTRY, sidebarPreferences } from "$lib/components/shell/sidebar-preferences.svelte";
    import UserAvatar from "$lib/components/user-avatar.svelte";
    import { isActive, PRIMARY_NAV, RESOURCE_NAV, SETTINGS_NAV, type NavItem } from "$lib/components/shell/navigation";

    const UPDATE_CHECK_INTERVAL_MS = 30 * 60 * 1000;
    const ACCOUNT_HREF = "/admin/settings/account";

    let version = $state<string | null>(null);
    let latestRelease = $state<ReleaseEntry | null>(null);

    async function loadVersions() {
        const [status, releases] = await Promise.allSettled([getUpdateStatus(), getReleases()]);
        if (status.status === "fulfilled") version = status.value.current_version;
        if (releases.status !== "fulfilled") return;
        const { latest_update, releases: entries } = releases.value;
        latestRelease = entries.find((entry) => entry.version === latest_update) ?? null;
    }

    $effect(() => {
        if (!auth.user) return;
        loadVersions();
        const timer = setInterval(loadVersions, UPDATE_CHECK_INTERVAL_MS);
        return () => clearInterval(timer);
    });

    $effect(() => {
        if (!auth.user) return;
        void page.url.pathname;
        favorites.load();
    });

    const visibleResources = $derived(RESOURCE_NAV.filter((item) => sidebarPreferences.isVisible(item.href)));

    const accountLabel = $derived(auth.user?.email ?? auth.user?.username ?? "");

    async function signOut() {
        await logout();
        location.assign("/login");
    }
</script>

{#snippet link(item: NavItem)}
    <a class="cx-side__item" href={item.href} aria-current={isActive(item.href, page.url.pathname) ? "page" : undefined}>
        <item.icon class="cx-i" aria-hidden="true" />{item.title}
    </a>
{/snippet}

<aside class="cx-side db-side" aria-label="Main navigation">
    <div class="cx-side__brand db-brand">
        <span class="db-brand__name">
            <img class="db-brand__logo" src="/logo/logo-csfx.svg" alt="" />
            csfx.cloud
        </span>
        {#if version}<span class="db-version">v{version}</span>{/if}
    </div>
    <button class="cx-search db-search" type="button" onclick={() => commandPalette.show()}>
        <Search class="cx-i" aria-hidden="true" />
        Search
        <span class="db-kbd">&#8984;K</span>
    </button>

    {#each PRIMARY_NAV as item (item.href)}{@render link(item)}{/each}

    {#if visibleResources.length > 0}
        <div class="cx-side__section">Resources</div>
        {#each visibleResources as item (item.href)}{@render link(item)}{/each}
    {/if}

    {#if favorites.groups.length > 0 && sidebarPreferences.isVisible(FAVORITES_ENTRY)}
        <div class="cx-side__section">Favorites</div>
        {#each favorites.groups as group (group.id)}
            {@const href = `/resource-groups/${group.id}`}
            <a class="cx-side__item db-fav" {href} aria-current={isActive(href, page.url.pathname) ? "page" : undefined}>
                <RgIcon id={group.id} icon={group.icon} color={group.color} hasIconImage={group.has_icon_image} size={16} />
                <span class="db-fav__name">{group.name}</span>
            </a>
        {/each}
    {/if}

    <div class="db-side__foot">
        {#if latestRelease}
            <a class="db-update" href="/admin/settings/update">
                <ArrowUpCircle class="cx-i" aria-hidden="true" />
                <span>Update available<small>v{latestRelease.version} is ready</small></span>
            </a>
        {/if}
        {@render link(SETTINGS_NAV)}
        <div class="db-account">
            <a class="cx-side__item db-account__user" href={ACCOUNT_HREF} title={accountLabel}>
                {#if auth.user}<UserAvatar name={auth.user.username} gravatarEmail={auth.user.gravatar_email} size={22} />{/if}
                <span class="db-account__name">{accountLabel}</span>
            </a>
            <button class="cx-icon-btn cx-icon-btn--sm" type="button" aria-label="Log out" title="Log out" onclick={signOut}>
                <LogOut class="cx-i" aria-hidden="true" />
            </button>
        </div>
    </div>
</aside>

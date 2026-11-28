<script lang="ts">
    import { logout } from "$lib/auth/api";
    import { page } from "$app/state";
    import { ArrowUpCircle, ChevronsUpDown, LogOut, Search } from "@lucide/svelte";
    import { getReleases, getUpdateStatus, type ReleaseEntry } from "$lib/api/system";
    import { auth } from "$lib/auth/store.svelte";
    import { commandPalette } from "$lib/components/command-palette/command-palette-store.svelte.js";
    import RgIcon from "$lib/components/rg-icon.svelte";
    import { favorites } from "$lib/components/shell/favorites.svelte";
    import { FAVORITES_ENTRY, sidebarPreferences } from "$lib/components/shell/sidebar-preferences.svelte";
    import UserAvatar from "$lib/components/user-avatar.svelte";
    import { isActive, PRIMARY_NAV, RESOURCE_NAV, SETTINGS_NAV, type NavItem } from "$lib/components/shell/navigation";

    const UPDATE_CHECK_INTERVAL_MS = 30 * 60 * 1000;

    let version = $state<string | null>(null);
    let latestRelease = $state<ReleaseEntry | null>(null);
    let menuOpen = $state(false);
    let account = $state<HTMLElement>();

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

    async function signOut() {
        menuOpen = false;
        await logout();
        location.assign("/login");
    }

    function closeOnOutsideClick(event: MouseEvent) {
        if (menuOpen && !account?.contains(event.target as Node)) menuOpen = false;
    }

    function closeOnEscape(event: KeyboardEvent) {
        if (event.key === "Escape") menuOpen = false;
    }
</script>

{#snippet link(item: NavItem)}
    <a class="cx-side__item" href={item.href} aria-current={isActive(item.href, page.url.pathname) ? "page" : undefined}>
        <item.icon class="cx-i" aria-hidden="true" />{item.title}
    </a>
{/snippet}

<svelte:window onclick={closeOnOutsideClick} onkeydown={closeOnEscape} />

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
        <div class="db-account" bind:this={account}>
            {#if menuOpen}
                <div class="db-menu" role="menu" aria-label="Account menu">
                    <a
                        class="cx-side__item"
                        role="menuitem"
                        href={SETTINGS_NAV.href}
                        onclick={() => (menuOpen = false)}
                    >
                        <SETTINGS_NAV.icon class="cx-i" aria-hidden="true" />{SETTINGS_NAV.title}
                    </a>
                    <div class="db-menu__separator" role="separator"></div>
                    <button class="cx-side__item db-action" type="button" role="menuitem" onclick={signOut}>
                        <LogOut class="cx-i" aria-hidden="true" />Log out
                    </button>
                </div>
            {/if}
            <button
                class="cx-side__item db-action"
                type="button"
                aria-haspopup="menu"
                aria-expanded={menuOpen}
                onclick={() => (menuOpen = !menuOpen)}
            >
                {#if auth.user}<UserAvatar name={auth.user.username} gravatarEmail={auth.user.gravatar_email} size={22} />{/if}
                <span style="flex: 1; overflow: hidden; text-overflow: ellipsis">{auth.user?.email ?? auth.user?.username ?? ""}</span>
                <ChevronsUpDown class="cx-i" aria-hidden="true" />
            </button>
        </div>
    </div>
</aside>

<script lang="ts">
    import { page } from "$app/state";
    import { ArrowUpCircle, Search } from "@lucide/svelte";
    import { getResourceGroup, type ResourceGroup } from "$lib/api/resource-groups";
    import { getReleases, getUpdateStatus, type ReleaseEntry } from "$lib/api/system";
    import { auth } from "$lib/auth/store.svelte";
    import { commandPalette } from "$lib/components/command-palette/command-palette-store.svelte.js";
    import RgIcon from "$lib/components/rg-icon.svelte";
    import { favorites } from "$lib/components/shell/favorites.svelte";
    import { navCounts } from "$lib/components/shell/nav-counts.svelte";
    import { FAVORITES_ENTRY, sidebarPreferences } from "$lib/components/shell/sidebar-preferences.svelte";
    import { pluralize } from "$lib/utils/format";
    import UserAvatar from "$lib/components/user-avatar.svelte";
    import { findNavItem, findNavSection, NAV_SECTIONS, SETTINGS_NAV, UPDATES_NAV, type NavItem } from "$lib/components/shell/navigation";

    const UPDATE_CHECK_INTERVAL_MS = 30 * 60 * 1000;
    const COUNTS_INTERVAL_MS = 15_000;
    const ACCOUNT_HREF = "/admin/settings/account";
    const GROUP_PATH = /^\/resource-groups\/([^/]+)/;
    const RESOURCES_SECTION = "resources";
    const HOME_SECTION = "home";

    let version = $state<string | null>(null);
    let latestRelease = $state<ReleaseEntry | null>(null);
    let picked = $state<string | null>(null);
    let group = $state<ResourceGroup | null>(null);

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
        navCounts.load();
        const timer = setInterval(() => navCounts.load(), COUNTS_INTERVAL_MS);
        return () => clearInterval(timer);
    });

    $effect(() => {
        if (!auth.user) return;
        void page.url.pathname;
        favorites.load();
    });

    $effect(() => {
        void page.url.pathname;
        picked = null;
    });

    $effect(() => {
        const id = GROUP_PATH.exec(page.url.pathname)?.[1];
        if (!id || !auth.user) {
            group = null;
            return;
        }
        if (group?.id !== id) getResourceGroup(id).then((loaded) => (group = loaded)).catch(() => (group = null));
    });

    const currentItem = $derived(findNavItem(page.url.pathname));
    const section = $derived(NAV_SECTIONS.find((entry) => entry.id === picked) ?? findNavSection(page.url.pathname));
    const items = $derived(section.id === RESOURCES_SECTION ? section.items.filter((item) => item === section.items[0] || sidebarPreferences.isVisible(item.href)) : section.items);
    const showFavorites = $derived(section.id === HOME_SECTION && favorites.groups.length > 0 && sidebarPreferences.isVisible(FAVORITES_ENTRY));
    const activeGroup = $derived(section.id === RESOURCES_SECTION ? group : null);
    const subtitle = $derived(activeGroup ? "Resource group" : section.id === RESOURCES_SECTION ? `${pluralize(navCounts.resources, "resource")} in ${pluralize(navCounts.groups, "group")}` : version ? `csfx.cloud v${version}` : null);
    const accountLabel = $derived(auth.user?.email ?? auth.user?.username ?? "");
</script>

{#snippet link(item: NavItem)}
    <a class="nv-it" href={item.href} aria-current={item === currentItem ? "page" : undefined}>
        <item.icon class="cx-i" aria-hidden="true" /><span>{item.title}</span>
        {#if navCounts.forHref(item.href) !== undefined}<small>{navCounts.forHref(item.href)}</small>{/if}
    </a>
{/snippet}

<aside class="nv" aria-label="Main navigation">
    <nav class="nv-rail" aria-label="Sections">
        <a class="nv-mark" href="/" aria-label="csfx.cloud home"><img class="nv-logo" src="/logo/logo-csfx.svg" alt="" /></a>
        {#each NAV_SECTIONS as entry (entry.id)}
            <button class="nv-r" type="button" aria-pressed={entry === section} aria-label={entry.label} title={entry.label} onclick={() => (picked = entry.id)}>
                <svg class="cx-i" viewBox="0 0 24 24" aria-hidden="true">
                    <rect class="fr" x="3" y="3" width="18" height="18" rx="5"></rect>
                    <g class="gl">{#each entry.glyph as path (path)}<path d={path}></path>{/each}</g>
                </svg>
            </button>
        {/each}
        <div class="nv-rail__foot">
            <a class="nv-r" href={SETTINGS_NAV.href} aria-label="Settings" title="Settings">
                <svg class="cx-i" viewBox="0 0 24 24" aria-hidden="true">
                    <rect class="fr" x="3" y="3" width="18" height="18" rx="5"></rect>
                    <g class="gl">
                        <path d="M8 9.5h3M14.5 9.5H16M8 14.5h.5M12 14.5h4"></path>
                        <circle cx="12.75" cy="9.5" r="1.4"></circle>
                        <circle cx="10.25" cy="14.5" r="1.4"></circle>
                    </g>
                </svg>
            </a>
            <a class="nv-av" href={ACCOUNT_HREF} title={accountLabel} aria-label="Account">
                {#if auth.user}<UserAvatar name={auth.user.username} gravatarEmail={auth.user.gravatar_email} size={24} />{/if}
            </a>
        </div>
    </nav>
    <div class="nv-panel">
        <div class="nv-head">
            {#if activeGroup}
                <span class="nv-head__group">
                    <RgIcon id={activeGroup.id} icon={activeGroup.icon} color={activeGroup.color} hasIconImage={activeGroup.has_icon_image} size={20} />
                    <b>{activeGroup.name}</b>
                </span>
            {:else}
                <b>{section.label}</b>
            {/if}
            {#if subtitle}<small>{subtitle}</small>{/if}
        </div>
        <button class="cx-search db-search" type="button" onclick={() => commandPalette.show()}>
            <Search class="cx-i" aria-hidden="true" />
            Search
            <span class="db-kbd">&#8984;K</span>
        </button>
        {#key section.id}
            <div class="nv-sec">
                {#each items as item, index (item.href)}
                    {#if item.group && item.group !== items[index - 1]?.group}<div class="nv-grp">{item.group}</div>{/if}
                    {@render link(item)}
                {/each}
                {#if showFavorites}
                    <div class="nv-grp">Favorites</div>
                    {#each favorites.groups as group (group.id)}
                        {@const href = `/resource-groups/${group.id}`}
                        <a class="nv-it" {href} aria-current={currentItem?.href !== href && page.url.pathname.startsWith(href) ? "page" : undefined}>
                            <RgIcon id={group.id} icon={group.icon} color={group.color} hasIconImage={group.has_icon_image} size={16} />
                            <span>{group.name}</span>
                        </a>
                    {/each}
                {/if}
            </div>
        {/key}
        <div class="nv-foot">
            {#if latestRelease}
                <a class="up-pill" href={UPDATES_NAV.href} aria-label="Update available. Open updates">
                    <ArrowUpCircle class="cx-i" aria-hidden="true" />
                    <span class="up-pill__t"><b>Update available</b><small>v{latestRelease.version} is ready</small></span>
                    <span class="up-pill__dot" aria-hidden="true"></span>
                </a>
            {/if}
        </div>
    </div>
</aside>

<script lang="ts">
    import type { Component, Snippet } from "svelte";
    import { ChevronLeft, Network, ShieldCheck, SlidersHorizontal, Users } from "@lucide/svelte";
    import { page } from "$app/state";
    import GroupHero from "$lib/components/resource-group/group-hero.svelte";
    import { useResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import { breadcrumb } from "$lib/components/shell/breadcrumb.svelte";

    interface SettingsLink {
        href: string;
        label: string;
        icon: Component;
    }

    interface SettingsGroup {
        title: string;
        links: SettingsLink[];
    }

    let { children }: { children: Snippet } = $props();

    const rg = useResourceGroupState();
    const base = `/resource-groups/${rg.rgId}`;
    const root = `${base}/settings`;

    const groups: SettingsGroup[] = [
        { title: "Group", links: [{ href: `${root}/general`, label: "General", icon: SlidersHorizontal }] },
        { title: "Access", links: [{ href: `${root}/access`, label: "Members", icon: Users }] },
        {
            title: "Networking",
            links: [
                { href: `${root}/vpn`, label: "VPN", icon: ShieldCheck },
                { href: `${root}/site-to-site`, label: "Site-to-site", icon: Network },
            ],
        },
    ];

    const current = $derived(groups.flatMap((group) => group.links).find((link) => page.url.pathname.startsWith(link.href)));

    $effect(() => {
        breadcrumb.set(rg.group ? `${rg.group.name} / Settings${current ? ` / ${current.label}` : ""}` : null);
        return () => breadcrumb.set(null);
    });
</script>

{#if rg.group}
    <div class="db-content" style="flex: none; padding-bottom: 0">
        <GroupHero
            group={rg.group}
            {base}
            health={rg.health}
            onupdated={(updated) => (rg.group = updated)}
            onerror={(message) => (rg.error = message)}
        />
    </div>
{/if}

<div class="st-main">
    <nav class="st-nav" aria-label="Resource group settings">
        <a class="ga-back" href={base} style="margin: 0 10px 8px">
            <ChevronLeft class="cx-i" aria-hidden="true" />
            {rg.group?.name ?? "Resource group"}
        </a>
        <h1>Settings</h1>
        {#each groups as group, index (group.title)}
            <div class="cx-side__section" style={index === 0 ? "padding-top: 4px" : ""}>{group.title}</div>
            {#each group.links as link (link.href)}
                <a class="cx-side__item" href={link.href} aria-current={page.url.pathname.startsWith(link.href) ? "page" : undefined}>
                    <link.icon class="cx-i" aria-hidden="true" />{link.label}
                </a>
            {/each}
        {/each}
    </nav>
    <div class="st-body">
        {#if rg.loading}
            <div class="db-skeleton sv-skeleton" aria-hidden="true"></div>
        {:else if !rg.group}
            <p class="cx-hint cx-hint--error">{rg.error ?? "Resource group not found"}</p>
        {:else}
            {@render children()}
        {/if}
    </div>
</div>

<script lang="ts">
    import "@fontsource-variable/inter/index.css";
    import "$lib/styles/csfx-design-system.css";
    import "$lib/styles/csfx-app.css";
    import "$lib/styles/csfx-components.css";
    import "$lib/styles/csfx-resource-group.css";
    import "$lib/styles/csfx-database.css";
    import "$lib/styles/csfx-telemetry.css";
    import "$lib/styles/csfx-nav.css";
    import "$lib/styles/csfx-topbar.css";
    import AppSidebar from "$lib/components/shell/app-sidebar.svelte";
    import AppTopbar from "$lib/components/shell/app-topbar.svelte";
    import PageCrumb from "$lib/components/shell/page-crumb.svelte";
    import CommandPalette from "$lib/components/command-palette/command-palette.svelte";

    let { children } = $props();
</script>

<div class="cx-root">
    <div class="cx-shell db-shell">
        <AppSidebar />
        <div class="db-main">
            <AppTopbar />
            <PageCrumb />
            <main class="db-view">
                {@render children()}
            </main>
        </div>
    </div>
</div>
<CommandPalette />

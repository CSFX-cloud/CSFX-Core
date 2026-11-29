<script lang="ts">
    import "@fontsource-variable/inter/index.css";
    import "$lib/styles/csfx-design-system.css";
    import "$lib/styles/csfx-app.css";

    let { children } = $props();
</script>

<div class="cx-root" style="height: 100dvh; padding: 12px">
    {@render children()}
</div>

<script lang="ts">
    import type { Snippet } from "svelte";
    import SideDrawer from "$lib/components/shell/side-drawer.svelte";

    type Props = {
        title: string;
        subtitle?: string;
        wide?: boolean;
        onclose?: () => void;
        footer?: Snippet;
        children: Snippet;
    };

    let { title, subtitle, wide = false, onclose, footer, children }: Props = $props();

    let visible = $state(false);

    export function open() {
        visible = true;
    }

    export function close() {
        if (!visible) return;
        visible = false;
        onclose?.();
    }
</script>

<SideDrawer open={visible} {title} {subtitle} {wide} onclose={close} {footer}>
    {@render children()}
</SideDrawer>

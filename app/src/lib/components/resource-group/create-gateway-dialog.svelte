<script lang="ts">
    import CreateGatewayForm from "./create-gateway-form.svelte";
    import FormDrawer from "$lib/components/design-system/form-drawer.svelte";

    let { rgId, onCreated }: { rgId: string; onCreated: (gatewayId: string) => Promise<void> } = $props();

    let dialog = $state<FormDrawer | null>(null);

    export function open() {
        dialog?.open();
    }

    async function created(gatewayId: string) {
        dialog?.close();
        await onCreated(gatewayId);
    }
</script>

<FormDrawer bind:this={dialog} title="Create API gateway">
    <CreateGatewayForm {rgId} onCreated={created} oncancel={() => dialog?.close()} />
</FormDrawer>

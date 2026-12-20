<script lang="ts">
    import { listExportTargets, type ExportTarget, type ScopeKind } from "$lib/api/exports";
    import ExportDialog from "$lib/components/settings/export-dialog.svelte";

    type Props = { onCreated?: () => Promise<void> };

    let { onCreated = async () => {} }: Props = $props();

    let dialog = $state<ExportDialog | null>(null);
    let targets = $state<ExportTarget[]>([]);

    export async function open(kind: ScopeKind, id: string, name: string) {
        targets = await listExportTargets().catch(() => []);
        dialog?.open({ kind, id, name });
    }
</script>

<ExportDialog bind:this={dialog} {targets} {onCreated} />

<script lang="ts">
    import { getDatabaseCredentials, rotateDatabasePassword, type DatabaseCredentials, type ManagedDatabase } from "$lib/api/databases";
    import CodeBlock from "$lib/components/resource-group/code-block.svelte";
    import ModalDialog from "$lib/components/resource-group/modal-dialog.svelte";
    import { saveBlob } from "$lib/utils/download";

    let { groupId, database }: { groupId: string; database: ManagedDatabase } = $props();

    let credentials = $state<DatabaseCredentials | null>(null);
    let dialog = $state<ModalDialog | null>(null);
    let busy = $state(false);
    let error = $state<string | null>(null);

    const reference = $derived(`DATABASE_URL=vault://${database.id}/database-url\nDATABASE_READ_URL=vault://${database.id}/database-url-read-only`);

    async function load(action: typeof getDatabaseCredentials) {
        busy = true;
        error = null;
        try {
            credentials = await action(groupId, database.id);
            dialog?.close();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to read the credentials";
        } finally {
            busy = false;
        }
    }

    function downloadAuthority(certificate: string) {
        saveBlob(new Blob([certificate], { type: "application/x-pem-file" }), `${database.name}-ca.crt`);
    }
</script>

<div class="cx-sections">
    <section class="cx-section" aria-labelledby="database-bind">
        <div class="cx-section__head">
            <div>
                <h2 id="database-bind">From a container in this resource group</h2>
                <p>Set these environment variables. The password is filled in when the container starts and never stored with it.</p>
            </div>
        </div>
        <CodeBlock filename="Environment" tag="env" language="ini" code={reference} />
    </section>
    <section class="cx-section" aria-labelledby="database-credentials">
        <div class="cx-section__head">
            <div>
                <h2 id="database-credentials">Connection strings</h2>
                <p>For tools on the resource group VPN. Every time they are shown is recorded.</p>
            </div>
            <div>
                {#if credentials}
                    {@const certificate = credentials.ca_certificate}
                    <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" onclick={() => downloadAuthority(certificate)}>Download CA certificate</button>
                {:else}
                    <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" disabled={busy} onclick={() => load(getDatabaseCredentials)}>Show credentials</button>
                {/if}
                <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" disabled={busy || database.status !== "running"} onclick={() => dialog?.open()}>Change password</button>
            </div>
        </div>
        {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
        {#if credentials}
            <CodeBlock filename="Read and write" tag="url" language="shell" code={credentials.url} />
            <CodeBlock filename="Read only" tag="url" language="shell" code={credentials.read_only_url} />
            <CodeBlock filename="Terminal" tag="psql" language="shell" code={`psql "${credentials.url}"`} />
        {/if}
    </section>
</div>

<ModalDialog bind:this={dialog} title="Change the password">
    <p>A new password is generated and the old one stops working at once. Restart containers that use this database so they read the new one.</p>
    {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
    <div class="md__foot">
        <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={() => dialog?.close()}>Cancel</button>
        <button class="cx-btn cx-btn--primary cx-btn--sm" type="button" disabled={busy} aria-busy={busy} onclick={() => load(rotateDatabasePassword)}>{busy ? "Changing" : "Change password"}</button>
    </div>
</ModalDialog>

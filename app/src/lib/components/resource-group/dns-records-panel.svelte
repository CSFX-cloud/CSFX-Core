<script lang="ts">
    import { Select } from "$lib/components/ui/select";
    import { untrack } from "svelte";
    import { Plus, Trash2 } from "@lucide/svelte";
    import { auth } from "$lib/auth/store.svelte";
    import { createDnsRecord, deleteDnsRecord, getDnsZone, listDnsRecords, type DnsRecord, type DnsZone } from "$lib/api/ingress";

    let { groupId }: { groupId: string } = $props();

    let records = $state<DnsRecord[]>([]);
    let zone = $state<DnsZone | null>(null);
    let busy = $state(false);
    let error = $state<string | null>(null);
    let loadStarted = false;

    let name = $state("");
    const RECORD_TYPES: { value: "A" | "CNAME"; label: string }[] = [
        { value: "A", label: "A" },
        { value: "CNAME", label: "CNAME" },
    ];

    let recordType = $state<"A" | "CNAME">("A");
    let value = $state("");

    const canSubmit = $derived(name.trim() !== "" && value.trim() !== "" && !busy);

    $effect(() => {
        if (auth.user && !loadStarted) {
            loadStarted = true;
            untrack(refresh);
        }
    });

    async function refresh() {
        try {
            [records, zone] = await Promise.all([listDnsRecords(groupId), getDnsZone()]);
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load dns records";
        }
    }

    async function handleCreate() {
        busy = true;
        try {
            await createDnsRecord(groupId, { name: name.trim(), record_type: recordType, value: value.trim() });
            name = "";
            value = "";
            await refresh();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to create dns record";
        } finally {
            busy = false;
        }
    }

    async function handleDelete(record: DnsRecord) {
        if (!confirm(`Remove ${record.name}?`)) return;
        try {
            await deleteDnsRecord(groupId, record.id);
            await refresh();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to delete dns record";
        }
    }
</script>

<div class="cx-sections">
    {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}

    <section class="cx-section" aria-labelledby="dns-title">
        <div class="cx-section__head">
            <div>
                <h2 id="dns-title">Local DNS</h2>
                <p>
                    {#if zone}
                        The platform serves the zone <code>{zone.zone}</code>{zone.servers.length > 0 ? ` from ${zone.servers.join(", ")}` : ""}.
                        Gateway endpoints and routes inside the zone resolve automatically, the control plane answers to <code>{zone.console_host}</code>.
                    {:else}
                        The platform serves a local zone. Gateway endpoints and routes inside it resolve automatically.
                    {/if}
                    Trust the cluster CA to use HTTPS: <a class="cx-link" href="/api/setup/ca.crt" download="csfx-ca.crt">download CA</a>.
                </p>
            </div>
        </div>
        <form
            class="cx-form"
            onsubmit={(event) => {
                event.preventDefault();
                if (canSubmit) handleCreate();
            }}
        >
            <div class="cx-form__row">
                <div><label for="dns-name">Name</label><p>Hostname the record answers for.</p></div>
                <div class="cx-form__fields">
                    <input id="dns-name" class="cx-control" placeholder={`db.${zone?.zone ?? "csfx.internal"}`} autocomplete="off" bind:value={name} />
                </div>
            </div>
            <div class="cx-form__row">
                <div><label for="dns-value">Target</label><p>An address for A records, a hostname for CNAME records.</p></div>
                <div class="cx-form__fields">
                    <Select class="cx-control" aria-label="Type" bind:value={recordType} options={RECORD_TYPES} />
                    <input id="dns-value" class="cx-control" placeholder={recordType === "A" ? "10.0.0.9" : "target.example.com"} autocomplete="off" bind:value={value} />
                </div>
            </div>
            <div class="cx-form__foot">
                <p>Manual records live next to the ones the platform creates.</p>
                <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" disabled={!canSubmit} aria-busy={busy}>
                    <Plus class="cx-i" aria-hidden="true" />
                    Add record
                </button>
            </div>
        </form>
    </section>

    <section class="cx-section" aria-labelledby="dns-records">
        <div class="cx-section__head"><div><h2 id="dns-records">Manual records</h2></div></div>
        <div class="cx-table-frame">
            <table class="cx-table cx-data-table">
                <thead><tr><th>Name</th><th>Type</th><th>Value</th><th>TTL</th><th><span class="db-sr-only">Actions</span></th></tr></thead>
                <tbody>
                    {#each records as record (record.id)}
                        <tr>
                            <td><code>{record.name}</code></td>
                            <td class="cx-soft">{record.record_type}</td>
                            <td><code>{record.value}</code></td>
                            <td class="cx-num">{record.ttl}</td>
                            <td>
                                <div class="db-actions" style="justify-content: flex-end">
                                    <button class="cx-icon-btn cx-icon-btn--sm nd-danger" type="button" aria-label="Remove {record.name}" title="Remove record" onclick={() => handleDelete(record)}>
                                        <Trash2 class="cx-i" aria-hidden="true" />
                                    </button>
                                </div>
                            </td>
                        </tr>
                    {:else}
                        <tr><td colspan="5" class="cx-soft">No manual records yet.</td></tr>
                    {/each}
                </tbody>
            </table>
        </div>
    </section>
</div>

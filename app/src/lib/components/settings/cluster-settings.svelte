<script lang="ts">
    import { NumberInput } from "$lib/components/ui/number-input";
    import { onMount } from "svelte";
    import SettingsPage from "$lib/components/settings/settings-page.svelte";
    import SettingsSection from "$lib/components/settings/settings-section.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import Switch from "$lib/components/shell/switch.svelte";
    import { getClusterVip, getMasterScheduling, updateClusterVip, updateMasterScheduling } from "$lib/api/cluster";

    const DEFAULT_PREFIX_LENGTH = 24;
    const DEFAULT_ROUTER_ID = 51;
    const IPV4_PATTERN = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/;

    let address = $state("");
    let prefixLength = $state(String(DEFAULT_PREFIX_LENGTH));
    let routerId = $state(String(DEFAULT_ROUTER_ID));
    let stored = $state("");
    let loading = $state(true);
    let saving = $state(false);
    let error = $state<string | null>(null);
    let saved = $state(false);
    let mastersEnabled = $state(false);
    let mastersBusy = $state(false);

    const snapshot = $derived(`${address.trim()}|${prefixLength}|${routerId}`);

    function validate(): string | null {
        const octets = IPV4_PATTERN.exec(address.trim())?.slice(1).map(Number);
        if (!octets || octets.some((octet) => octet > 255)) return "address must be an ipv4 address";
        const prefix = Number(prefixLength);
        if (!Number.isInteger(prefix) || prefix < 8 || prefix > 30) return "prefix length must be between 8 and 30";
        const router = Number(routerId);
        if (!Number.isInteger(router) || router < 1 || router > 255) return "router id must be between 1 and 255";
        return null;
    }

    async function load() {
        loading = true;
        try {
            const vip = await getClusterVip();
            if (vip) {
                address = vip.address;
                prefixLength = String(vip.prefix_length);
                routerId = String(vip.router_id);
            }
            stored = snapshot;
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "failed to load floating address";
        } finally {
            loading = false;
        }
    }

    async function save() {
        const problem = validate();
        if (problem) {
            error = problem;
            return;
        }
        saving = true;
        saved = false;
        try {
            await updateClusterVip({
                address: address.trim(),
                prefix_length: Number(prefixLength),
                router_id: Number(routerId),
            });
            stored = snapshot;
            error = null;
            saved = true;
        } catch (e) {
            error = e instanceof Error ? e.message : "failed to save floating address";
        } finally {
            saving = false;
        }
    }

    async function loadMasters() {
        try {
            mastersEnabled = await getMasterScheduling();
        } catch (e) {
            error = e instanceof Error ? e.message : "failed to load master scheduling";
        }
    }

    async function toggleMasters(enabled: boolean) {
        mastersBusy = true;
        try {
            mastersEnabled = await updateMasterScheduling(enabled);
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "failed to save master scheduling";
        } finally {
            mastersBusy = false;
        }
    }

    onMount(async () => {
        await load();
        await loadMasters();
    });
</script>

<SettingsPage title="Cluster" description="High availability for the control plane." {error}>
    <SettingsSection
        id="st-masters"
        title="Workloads on masters"
        description="Masters hold the certificate authority, the secret store, the database and etcd, so they stay free of workloads by default. Allow it on small clusters that have no dedicated workers. Running workloads are not moved when you change this, and site builds never run on masters."
    >
        {#if loading}
            <div class="db-skeleton db-skeleton--row" style="width: 200px" aria-hidden="true"></div>
        {:else}
            <div class="st-split">
                <StatusIndicator tone={mastersEnabled ? "warning" : "success"} label={mastersEnabled ? "Masters accept workloads" : "Masters are protected"} />
                <Switch checked={mastersEnabled} label="Allow workloads on masters" disabled={mastersBusy} onchange={toggleMasters} />
            </div>
        {/if}
    </SettingsSection>
    <SettingsSection
        id="st-vip"
        title="Floating address"
        description="One address that always points to a healthy master. Pick an unused address in the same subnet as all masters. Masters apply a change within about a minute and restart their gateway briefly. Object storage replication is fixed when the cluster is created and is not changed by this setting. Failover needs three masters."
    >
        {#if loading}
            <div class="db-skeleton db-skeleton--row" style="width: 200px" aria-hidden="true"></div>
        {:else}
            <form
                class="cx-field"
                style="max-width: 420px"
                onsubmit={(event) => {
                    event.preventDefault();
                    save();
                }}
            >
                <label class="cx-label" for="vip-address">Address</label>
                <input class="cx-input" id="vip-address" type="text" placeholder="192.168.1.50" bind:value={address} />
                <label class="cx-label" for="vip-prefix">Prefix length</label>
                <NumberInput class="cx-input" id="vip-prefix" min={8} max={30} bind:value={prefixLength} />
                <label class="cx-label" for="vip-router">Router id</label>
                <NumberInput class="cx-input" id="vip-router" min={1} max={255} bind:value={routerId} />
                <div class="st-row">
                    <button class="cx-btn cx-btn--secondary cx-btn--sm" type="submit" disabled={saving || !address.trim() || snapshot === stored} aria-busy={saving}>
                        {saving ? "Saving" : "Save"}
                    </button>
                </div>
                {#if saved && !saving}<StatusIndicator tone="success" label="Saved" />{/if}
            </form>
        {/if}
    </SettingsSection>
</SettingsPage>

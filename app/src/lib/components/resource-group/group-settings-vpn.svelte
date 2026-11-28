<script lang="ts">
    import { onMount } from "svelte";
    import { Plus, Trash2 } from "@lucide/svelte";
    import { createVpnConfig, listVpnPeers, revokeVpnPeer, type VpnPeer } from "$lib/api/resource-groups";
    import { saveBlob } from "$lib/utils/download";

    let { groupId }: { groupId: string } = $props();

    let peers = $state<VpnPeer[]>([]);
    let loading = $state(true);
    let busy = $state(false);
    let error = $state<string | null>(null);

    async function load() {
        try {
            peers = await listVpnPeers(groupId);
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load VPN peers";
        } finally {
            loading = false;
        }
    }

    async function run(action: () => Promise<void>, failure: string) {
        busy = true;
        try {
            await action();
            await load();
        } catch (e) {
            error = e instanceof Error ? e.message : failure;
        } finally {
            busy = false;
        }
    }

    const addPeer = () =>
        run(async () => {
            const { blob, filename } = await createVpnConfig(groupId);
            saveBlob(blob, filename);
        }, "VPN config download failed");

    const revoke = (peer: VpnPeer) => run(() => revokeVpnPeer(groupId, peer.id), "Failed to revoke VPN peer");

    onMount(load);
</script>

<section class="cx-panel st-panel" id="vpn" aria-labelledby="gs-vpn">
    <div class="cx-panel__head" style="padding: 0; align-items: center">
        <div><h3 id="gs-vpn">VPN</h3><p>WireGuard peers that can reach this group's private network.</p></div>
        <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" disabled={busy} aria-busy={busy} onclick={addPeer}>
            <Plus class="cx-i" aria-hidden="true" />
            {busy ? "Working" : "Add peer"}
        </button>
    </div>
    {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
    {#if loading}
        <div class="db-skeleton-list" aria-hidden="true">
            {#each { length: 2 } as _, index (index)}<span class="db-skeleton db-skeleton--row"></span>{/each}
        </div>
    {:else if peers.length === 0}
        <p class="cx-hint">No peers yet. Adding a peer downloads its WireGuard config once.</p>
    {:else}
        <div class="db-scroll">
            <table class="cx-table">
                <thead><tr><th>Owner</th><th>Tunnel address</th><th>Created</th><th><span class="db-sr-only">Actions</span></th></tr></thead>
                <tbody>
                    {#each peers as peer (peer.id)}
                        <tr>
                            <td>{peer.username ?? "—"}</td>
                            <td class="cx-mono">{peer.client_tunnel_ip}</td>
                            <td class="cx-soft">{peer.created_at.slice(0, 10)}</td>
                            <td>
                                <button class="cx-icon-btn cx-icon-btn--sm nd-danger" type="button" aria-label="Revoke peer {peer.client_tunnel_ip}" title="Revoke peer" disabled={busy} onclick={() => revoke(peer)}>
                                    <Trash2 class="cx-i" aria-hidden="true" />
                                </button>
                            </td>
                        </tr>
                    {/each}
                </tbody>
            </table>
        </div>
    {/if}
</section>

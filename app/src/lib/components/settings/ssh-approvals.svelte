<script lang="ts">
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import SettingsSection from "$lib/components/settings/settings-section.svelte";
    import { auth } from "$lib/auth/store.svelte";
    import { approveSshCertificateRequest, listSshCertificateRequests, type SshCertificateRequest } from "$lib/auth/api";
    import { minutesLeft, sshFingerprint, sshKeyType } from "$lib/utils/ssh";

    type Props = { onerror: (message: string | null) => void };

    let { onerror }: Props = $props();

    const POLL_INTERVAL_MS = 10_000;

    let requests = $state<SshCertificateRequest[]>([]);
    let fingerprints = $state<Record<string, string>>({});
    let approving = $state<string | null>(null);

    async function load() {
        try {
            requests = await listSshCertificateRequests();
            for (const request of requests) {
                fingerprints[request.id] ??= await sshFingerprint(request.public_key);
            }
        } catch {
            requests = [];
        }
    }

    async function approve(request: SshCertificateRequest) {
        approving = request.id;
        try {
            await approveSshCertificateRequest(request.id);
            onerror(null);
        } catch (e) {
            onerror(e instanceof Error ? e.message : "failed to approve ssh certificate");
        } finally {
            approving = null;
            await load();
        }
    }

    $effect(() => {
        if (!auth.user) return;
        load();
        const timer = setInterval(load, POLL_INTERVAL_MS);
        return () => clearInterval(timer);
    });
</script>

{#if requests.length > 0}
    <SettingsSection
        id="st-ssh-approvals"
        title="Pending SSH certificates"
        description="An administrator asked for a 15 minute certificate for one node. Approve only when you know who asked and why. Compare the fingerprint with the one the requester sees."
        flush
    >
        <div class="cx-table-frame">
            <table class="cx-table cx-data-table">
                <thead><tr><th>Node</th><th>Requested by</th><th>Key</th><th>Expires</th><th><span class="db-sr-only">Actions</span></th></tr></thead>
                <tbody>
                    {#each requests as request (request.id)}
                        <tr>
                            <td>
                                <span class="rs-text">
                                    <b>{request.node ?? request.agent_id}</b>
                                    <span class="cx-mono">{request.principal}</span>
                                </span>
                            </td>
                            <td>{request.requester ?? request.requester_id}</td>
                            <td>
                                <span class="rs-text">
                                    <b>{sshKeyType(request.public_key)}</b>
                                    <span class="cx-mono" style="overflow-wrap: anywhere">{fingerprints[request.id] ?? ""}</span>
                                </span>
                            </td>
                            <td class="cx-num">in {minutesLeft(request.approval_expires_at)} min</td>
                            <td>
                                <div class="db-actions st-row-actions">
                                    {#if request.requester_id === auth.user?.id}
                                        <StatusIndicator tone="" label="Your request" />
                                    {:else}
                                        <button
                                            class="cx-btn cx-btn--primary cx-btn--sm"
                                            type="button"
                                            disabled={approving !== null}
                                            aria-busy={approving === request.id}
                                            onclick={() => approve(request)}>Approve</button
                                        >
                                    {/if}
                                </div>
                            </td>
                        </tr>
                    {/each}
                </tbody>
            </table>
        </div>
    </SettingsSection>
{/if}

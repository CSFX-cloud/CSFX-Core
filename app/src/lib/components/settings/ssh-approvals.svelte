<script lang="ts">
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import SettingsSection from "$lib/components/settings/settings-section.svelte";
    import { auth } from "$lib/auth/store.svelte";
    import { listSshCertificateRequests, type SshCertificateRequest } from "$lib/auth/api";
    import { minutesLeft, sshFingerprint, sshKeyType } from "$lib/utils/ssh";

    const POLL_INTERVAL_MS = 10_000;

    let requests = $state<SshCertificateRequest[]>([]);
    let fingerprints = $state<Record<string, string>>({});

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
        description="An administrator asked for a 15 minute certificate for one node. Approve on your own computer with a registered hardware key, only when you know who asked and why. Take the fingerprint from the requester, not from this page."
        flush
    >
        <div class="cx-table-frame">
            <table class="cx-table cx-data-table">
                <thead><tr><th>Node</th><th>Requested by</th><th>Key</th><th>Expires</th><th>Approve with</th></tr></thead>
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
                                <span class="rs-text">
                                    <span class="cx-mono" style="overflow-wrap: anywhere">csfx ssh approve {request.id} --fingerprint &lt;from requester&gt;</span>
                                    {#if request.requester_id === auth.user?.id}
                                        <StatusIndicator tone="" label="Your request" />
                                    {/if}
                                </span>
                            </td>
                        </tr>
                    {/each}
                </tbody>
            </table>
        </div>
    </SettingsSection>
{/if}

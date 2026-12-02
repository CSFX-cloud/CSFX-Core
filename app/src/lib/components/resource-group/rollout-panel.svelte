<script lang="ts">
    import { ShieldCheck } from "@lucide/svelte";
    import type { Workload } from "$lib/api/resource-groups";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import { formatAge, formatUtc } from "$lib/utils/format";
    import { imageTag, nextTrafficShare, rolloutStep, ROLLOUT_STEPS } from "$lib/utils/rollout";

    const SHORT_ID_LENGTH = 8;
    const FULL_SHARE = 100;

    type Props = { next: Workload; previous: Workload; owner?: string };

    let { next, previous, owner }: Props = $props();

    const step = $derived(rolloutStep(next, previous));
    const nextShare = $derived(nextTrafficShare(next, previous));
    const name = $derived(next.service_name ?? next.name);
    const replicas = $derived([
        { workload: next, share: nextShare, current: true },
        { workload: previous, share: FULL_SHARE - nextShare, current: false },
    ]);

    function stepNote(index: number): string {
        if (index === 0) return next.created_at.slice(11, 19);
        if (index < step) return "done";
        return index === step ? "in progress" : "-";
    }
</script>

<div class="rg-roll">
    <div class="rg-roll__head">
        <div>
            <h3>Rolling out {name}</h3>
            <p>
                {imageTag(previous.image)} to {imageTag(next.image)} &middot; {next.image} &middot; started {formatUtc(next.created_at)} UTC{owner ? ` by ${owner}` : ""}
            </p>
        </div>
    </div>
    <ol class="rg-roll__steps">
        {#each ROLLOUT_STEPS as label, index (label)}
            <li class:done={index < step} class:active={index === step}>
                <span class="rg-roll__bar"></span>
                <b>{label}</b>
                <small>{stepNote(index)}</small>
            </li>
        {/each}
    </ol>
    <div class="rg-roll__body">
        <table class="rg-roll__table">
            <thead><tr><th>Replica</th><th>Version</th><th>Status</th><th class="num">Traffic</th><th class="num">Age</th></tr></thead>
            <tbody>
                {#each replicas as replica (replica.workload.id)}
                    <tr>
                        <td class="mono">{replica.workload.id.slice(0, SHORT_ID_LENGTH)}</td>
                        <td><span class="rg-roll__dot" class:current={replica.current}></span>{imageTag(replica.workload.image)}</td>
                        <td><StatusIndicator status={replica.workload.status} /></td>
                        <td class="num mono">{replica.share}%</td>
                        <td class="num mono">{formatAge(replica.workload.created_at)}</td>
                    </tr>
                {/each}
            </tbody>
        </table>
        <div class="rg-roll__split">
            <p>Traffic split</p>
            <div class="rg-roll__meter"><span style="width: {nextShare}%"></span></div>
            <ul>
                <li><span class="rg-roll__dot current"></span>New version<b class="mono">{nextShare}%</b></li>
                <li><span class="rg-roll__dot"></span>Previous version<b class="mono">{FULL_SHARE - nextShare}%</b></li>
            </ul>
        </div>
    </div>
    <p class="rg-roll__note">
        <ShieldCheck class="cx-i" aria-hidden="true" />
        The previous version keeps serving until the new one is healthy. If a health check fails, csfx rolls back automatically.
    </p>
</div>

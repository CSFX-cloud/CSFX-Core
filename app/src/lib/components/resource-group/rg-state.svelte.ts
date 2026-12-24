import { getContext, setContext } from "svelte";
import type { ManagedDatabase } from "$lib/api/databases";
import type { ServerlessFunction } from "$lib/api/functions";
import type { Gateway } from "$lib/api/ingress";
import type { Cluster } from "$lib/api/kubernetes";
import { getResourceGroup, type Bucket, type ResourceGroup, type Volume, type Workload } from "$lib/api/resource-groups";
import type { Registry } from "$lib/api/registries";
import type { SiteSummary } from "$lib/api/sites";
import type { Vault } from "$lib/api/vaults";
import { loadGroupInventory } from "$lib/utils/delete-preview";
import { groupHealth } from "$lib/utils/group-health";
import { inventoryStatuses } from "$lib/utils/inventory-summary";
import type { OrganizationUser } from "$lib/api/users";
import { loadOwnership } from "$lib/utils/ownership";
import { isTransientStatus } from "$lib/utils/tone";

const CONTEXT_KEY = Symbol("resource-group-state");

export class ResourceGroupState {
    group = $state<ResourceGroup | null>(null);
    workloads = $state<Workload[]>([]);
    volumes = $state<Volume[]>([]);
    buckets = $state<Bucket[]>([]);
    gateways = $state<Gateway[]>([]);
    vaults = $state<Vault[]>([]);
    sites = $state<SiteSummary[]>([]);
    registries = $state<Registry[]>([]);
    functions = $state<ServerlessFunction[]>([]);
    clusters = $state<Cluster[]>([]);
    databases = $state<ManagedDatabase[]>([]);
    creators = $state(new Map<string, string>());
    users = $state<OrganizationUser[]>([]);
    loading = $state(true);
    error = $state<string | null>(null);
    actionBusy = $state(false);
    actionError = $state<string | null>(null);

    summaries = $derived([
        { label: "Containers", running: this.workloads.filter((w) => w.status === "running").length, total: this.workloads.length },
        { label: "Volumes", running: this.volumes.filter((v) => v.status === "attached" || v.status === "in_use").length, total: this.volumes.length },
        { label: "Buckets", running: this.buckets.filter((b) => b.status === "active").length, total: this.buckets.length },
    ]);

    health = $derived(groupHealth(this.group?.status ?? "", inventoryStatuses(this)));

    hasTransientStatus = $derived(
        this.workloads.some((w) => isTransientStatus(w.status)) ||
            this.clusters.some((c) => isTransientStatus(c.status)) ||
            this.databases.some((database) => isTransientStatus(database.status)) ||
            this.volumes.some((v) => isTransientStatus(v.status)) ||
            this.sites.some((site) => site.latest?.status === "queued" || site.latest?.status === "building"),
    );

    constructor(readonly rgId: string) {}

    loadOwnership = async () => {
        ({ creators: this.creators, users: this.users } = await loadOwnership());
    };

    run = async (action: (id: string) => Promise<unknown>, id: string, fallback: string) => {
        this.actionBusy = true;
        this.actionError = null;
        try {
            await action(id);
            await this.load();
        } catch (e) {
            this.actionError = e instanceof Error ? e.message : fallback;
        } finally {
            this.actionBusy = false;
        }
    };

    load = async () => {
        try {
            const [group, inventory] = await Promise.all([getResourceGroup(this.rgId), loadGroupInventory(this.rgId)]);
            this.group = group;
            ({
                workloads: this.workloads,
                volumes: this.volumes,
                buckets: this.buckets,
                gateways: this.gateways,
                vaults: this.vaults,
                sites: this.sites,
                registries: this.registries,
                functions: this.functions,
                clusters: this.clusters,
                databases: this.databases,
            } = inventory);
            return true;
        } catch (e) {
            this.error = e instanceof Error ? e.message : "Failed to load";
            return false;
        } finally {
            this.loading = false;
        }
    };
}

export function provideResourceGroupState(state: ResourceGroupState) {
    setContext(CONTEXT_KEY, state);
}

export function useResourceGroupState(): ResourceGroupState {
    return getContext<ResourceGroupState>(CONTEXT_KEY);
}

import { listBuckets, listResourceGroups, listVolumes, listWorkloads } from "$lib/api/resource-groups";

class NavCounts {
    groups = $state(0);
    vms = $state(0);
    containers = $state(0);
    volumes = $state(0);
    buckets = $state(0);

    get resources() {
        return this.vms + this.containers + this.volumes + this.buckets;
    }

    forHref(href: string): number | undefined {
        const counts: Record<string, number> = {
            "/resource-groups": this.groups,
            "/virtual-machines": this.vms,
            "/containers": this.containers,
            "/volumes": this.volumes,
            "/buckets": this.buckets,
        };
        return counts[href];
    }

    async load() {
        const [groups, workloads, volumes, buckets] = await Promise.allSettled([listResourceGroups(), listWorkloads(), listVolumes(), listBuckets()]);
        if (groups.status === "fulfilled") this.groups = groups.value.length;
        if (workloads.status === "fulfilled") {
            this.vms = workloads.value.filter((workload) => workload.runtime_class === "vm").length;
            this.containers = workloads.value.length - this.vms;
        }
        if (volumes.status === "fulfilled") this.volumes = volumes.value.length;
        if (buckets.status === "fulfilled") this.buckets = buckets.value.length;
    }
}

export const navCounts = new NavCounts();

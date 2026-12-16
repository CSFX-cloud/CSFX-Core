import { getResourceCounts } from "$lib/api/resource-groups";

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

    load = async () => {
        const counts = await getResourceCounts();
        this.groups = counts.resource_groups;
        this.vms = counts.vms;
        this.containers = counts.containers;
        this.volumes = counts.volumes;
        this.buckets = counts.buckets;
    };

    refresh = () => this.load().then(() => true, () => false);
}

export const navCounts = new NavCounts();

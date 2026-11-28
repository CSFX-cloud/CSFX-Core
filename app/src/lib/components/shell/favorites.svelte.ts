import { listResourceGroups, type ResourceGroup } from "$lib/api/resource-groups";

function byName(first: ResourceGroup, second: ResourceGroup): number {
    return first.name.localeCompare(second.name);
}

class Favorites {
    groups = $state<ResourceGroup[]>([]);

    async load() {
        try {
            this.groups = (await listResourceGroups()).filter((group) => group.pinned).sort(byName);
        } catch {
            this.groups = [];
        }
    }

    sync(group: ResourceGroup) {
        const others = this.groups.filter((entry) => entry.id !== group.id);
        this.groups = group.pinned ? [...others, group].sort(byName) : others;
    }
}

export const favorites = new Favorites();

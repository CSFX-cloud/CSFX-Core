import { listResourceGroups, updateResourceGroup, type ResourceGroup } from "$lib/api/resource-groups";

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

    async pin(group: ResourceGroup, pinned: boolean): Promise<ResourceGroup> {
        const updated = await updateResourceGroup(group.id, { pinned });
        this.sync(updated);
        return updated;
    }
}

export const favorites = new Favorites();

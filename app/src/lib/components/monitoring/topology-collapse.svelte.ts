import { SvelteSet } from "svelte/reactivity";

export const collapsed = { agents: new SvelteSet<string>(), roles: new SvelteSet<string>() };

export function toggleCollapsed(set: SvelteSet<string>, id: string) {
    if (set.has(id)) set.delete(id);
    else set.add(id);
}

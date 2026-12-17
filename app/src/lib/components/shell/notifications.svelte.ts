import { listEvents, type AlertEvent } from "$lib/api/events";

const RECENT_LIMIT = 3;

let open = $state<AlertEvent[]>([]);
let recent = $state<AlertEvent[]>([]);

async function load() {
    [open, recent] = await Promise.all([listEvents({ status: "open" }), listEvents({ limit: RECENT_LIMIT })]);
}

export const notifications = {
    get open() {
        return open;
    },
    get recent() {
        return recent;
    },
    get openCount() {
        return open.length;
    },
    load,
    refresh: () => load().then(() => true, () => false),
};

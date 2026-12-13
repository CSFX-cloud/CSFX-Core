import { listLogs } from "$lib/api/logs";
import { listUsers, type OrganizationUser } from "$lib/api/users";

const CREATE_SUFFIX = ".create";
const LOG_LIMIT = 200;

export interface Ownership {
    creators: Map<string, string>;
    users: OrganizationUser[];
}

export async function loadOwnership(): Promise<Ownership> {
    const [logs, users] = await Promise.allSettled([listLogs({ kind: "user", limit: LOG_LIMIT }), listUsers()]);
    const userList = users.status === "fulfilled" ? users.value : [];
    const names = new Map(userList.map((user) => [user.id, user.username]));
    const creators = new Map<string, string>();
    if (logs.status === "fulfilled") {
        for (const entry of logs.value.entries) {
            const name = entry.actor_user_id ? names.get(entry.actor_user_id) : undefined;
            if (entry.action?.endsWith(CREATE_SUFFIX) && entry.target_id && name && !creators.has(entry.target_id)) creators.set(entry.target_id, name);
        }
    }
    return { creators, users: userList };
}

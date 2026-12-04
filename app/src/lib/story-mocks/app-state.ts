import { GROUP_ID, storyUser } from "./resource-group-fixtures";

export function signedInPage(pathname: string, params: Record<string, string> = {}) {
    return {
        sveltekit_experimental: {
            state: { page: { url: new URL(pathname, location.origin), params: { id: GROUP_ID, ...params }, data: { user: storyUser } } },
        },
    };
}

export function signedOutPage(pathname: string) {
    return {
        sveltekit_experimental: {
            state: { page: { url: new URL(pathname, location.origin), params: {}, data: { user: null } } },
        },
    };
}

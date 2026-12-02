import { GROUP_ID, storyUser } from "./resource-group-fixtures";

export function signedInPage(pathname: string) {
    return {
        sveltekit_experimental: {
            state: { page: { url: new URL(pathname, location.origin), params: { id: GROUP_ID }, data: { user: storyUser } } },
        },
    };
}

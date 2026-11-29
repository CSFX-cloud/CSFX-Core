import type { Tone } from "$lib/utils/dashboard";

export interface ErrorContent {
    title: string;
    description: string;
    tone: Tone;
    needsLogin: boolean;
}

const KNOWN: Record<number, ErrorContent> = {
    401: { title: "Sign in required", description: "Your session has expired or you are not signed in.", tone: "warning", needsLogin: true },
    404: { title: "Page not found", description: "The page you are looking for does not exist or has been moved.", tone: "warning", needsLogin: false },
    500: { title: "Something went wrong", description: "The server hit an unexpected error. Try again in a moment.", tone: "danger", needsLogin: false },
};

const FALLBACK: ErrorContent = { title: "Request failed", description: "The request could not be completed.", tone: "danger", needsLogin: false };

export const errorContent = (status: number): ErrorContent => KNOWN[status] ?? FALLBACK;

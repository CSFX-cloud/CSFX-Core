import { FileQuestion, LockKeyhole, ServerCrash, TriangleAlert } from "@lucide/svelte";
import type { Component } from "svelte";

export interface ErrorContent {
    title: string;
    description: string;
    icon: Component;
    needsLogin: boolean;
}

const KNOWN: Record<number, ErrorContent> = {
    401: { title: "Sign in required", description: "Your session has expired or you are not signed in.", icon: LockKeyhole, needsLogin: true },
    404: { title: "Page not found", description: "The page you are looking for does not exist or has been moved.", icon: FileQuestion, needsLogin: false },
    500: { title: "Something went wrong", description: "The server hit an unexpected error. Try again in a moment.", icon: ServerCrash, needsLogin: false },
};

const FALLBACK: ErrorContent = { title: "Request failed", description: "The request could not be completed.", icon: TriangleAlert, needsLogin: false };

export const errorContent = (status: number): ErrorContent => KNOWN[status] ?? FALLBACK;

import { browser } from "$app/env";

export const SIDEBAR_STORAGE_KEY = "csfx-hidden-sidebar";
export const FAVORITES_ENTRY = "favorites";

function readHidden(): Set<string> {
    try {
        const parsed: unknown = JSON.parse(localStorage.getItem(SIDEBAR_STORAGE_KEY) ?? "[]");
        return new Set(Array.isArray(parsed) ? parsed.filter((entry): entry is string => typeof entry === "string") : []);
    } catch {
        return new Set();
    }
}

class SidebarPreferences {
    hidden = $state<Set<string>>(browser ? readHidden() : new Set());

    isVisible(entry: string): boolean {
        return !this.hidden.has(entry);
    }

    setVisible(entry: string, visible: boolean) {
        const next = new Set(this.hidden);
        if (visible) next.delete(entry);
        else next.add(entry);
        this.hidden = next;
        localStorage.setItem(SIDEBAR_STORAGE_KEY, JSON.stringify([...next]));
    }
}

export const sidebarPreferences = new SidebarPreferences();

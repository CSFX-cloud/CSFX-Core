import { tick } from "svelte";

const MENU_GAP_PX = 4;

export class AnchoredMenu {
    open = $state(false);
    trigger = $state<HTMLButtonElement>();
    panel = $state<HTMLElement>();
    keepOpenInside = false;
    position = $state({ top: 0, left: 0, right: 0 });

    toggle = async () => {
        if (this.open) {
            this.open = false;
            return;
        }
        const bounds = this.trigger?.getBoundingClientRect();
        if (bounds) this.position = { top: bounds.bottom + MENU_GAP_PX, left: bounds.left, right: window.innerWidth - bounds.right };
        this.open = true;
        await tick();
        if (bounds) this.openUpwardsIfClipped(bounds);
    };

    private openUpwardsIfClipped(bounds: DOMRect) {
        const height = this.panel?.offsetHeight ?? 0;
        if (this.position.top + height <= window.innerHeight) return;
        this.position.top = Math.max(MENU_GAP_PX, bounds.top - MENU_GAP_PX - height);
    }

    close = () => {
        this.open = false;
    };

    closeOnOutside = (event: MouseEvent) => {
        const target = event.target as Node;
        if (!this.open || this.trigger?.contains(target)) return;
        if (this.keepOpenInside && this.panel?.contains(target)) return;
        this.open = false;
    };

    closeOnKey = (event: KeyboardEvent) => {
        if (event.key === "Escape") this.open = false;
    };
}

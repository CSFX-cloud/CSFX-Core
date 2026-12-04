let detail = $state<string | null>(null);
let hidden = $state(false);

export const breadcrumb = {
    get detail() {
        return detail;
    },
    get hidden() {
        return hidden;
    },
    set(value: string | null) {
        detail = value;
    },
    hide(value: boolean) {
        hidden = value;
    },
};

export function hideBreadcrumb() {
    $effect(() => {
        breadcrumb.hide(true);
        return () => breadcrumb.hide(false);
    });
}

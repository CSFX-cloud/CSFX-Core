import { AppWindow, ArrowUpCircle, Bell, Box, Boxes, Cpu, Database, DatabaseZap, Gauge, Globe, HardDrive, Layers, LayoutDashboard, LayoutGrid, ScrollText, Network, Route, Server, Settings, Waypoints, Zap } from "@lucide/svelte";

export interface NavItem {
    title: string;
    href: string;
    icon: typeof Server;
    group?: string;
}

export const PRIMARY_NAV: NavItem[] = [
    { title: "Overview", href: "/", icon: LayoutDashboard },
    { title: "Nodes", href: "/nodes", icon: Server },
    { title: "Resource groups", href: "/resource-groups", icon: Layers },
    { title: "Topology", href: "/monitoring", icon: Network },
    { title: "Logs", href: "/logs", icon: ScrollText },
    { title: "Latency", href: "/latency", icon: Gauge },
    { title: "Tracing", href: "/tracing", icon: Waypoints },
];

export const RESOURCE_NAV: NavItem[] = [
    { title: "All resources", href: "/all-resources", icon: LayoutGrid },
    { title: "Virtual machines", href: "/virtual-machines", icon: Cpu, group: "Compute" },
    { title: "Containers", href: "/containers", icon: Box, group: "Compute" },
    { title: "Web Apps", href: "/web-apps", icon: AppWindow, group: "Compute" },
    { title: "Functions", href: "/functions", icon: Zap, group: "Compute" },
    { title: "Kubernetes", href: "/kubernetes", icon: Boxes, group: "Compute" },
    { title: "Databases", href: "/databases", icon: DatabaseZap, group: "Data & storage" },
    { title: "Buckets", href: "/buckets", icon: Database, group: "Data & storage" },
    { title: "Volumes", href: "/volumes", icon: HardDrive, group: "Data & storage" },
    { title: "DNS", href: "/dns", icon: Globe, group: "Networking" },
    { title: "API gateway", href: "/api-gateways", icon: Route, group: "Networking" },
];

export const SETTINGS_NAV: NavItem = { title: "Settings", href: "/admin/settings", icon: Settings };

export const NOTIFICATIONS_NAV: NavItem = { title: "Notifications", href: "/notifications", icon: Bell };

export const UPDATES_NAV: NavItem = { title: "Updates", href: "/admin/settings/update", icon: ArrowUpCircle };

export interface NavSection {
    id: string;
    label: string;
    glyph: string[];
    items: NavItem[];
}

export const NAV_SECTIONS: NavSection[] = [
    { id: "home", label: "Home", glyph: ["M8.25 16v-4.25L12 8.5l3.75 3.25V16z"], items: [PRIMARY_NAV[0], NOTIFICATIONS_NAV] },
    {
        id: "resources",
        label: "Resources",
        glyph: ["m12 7.75-4.5 2.5 4.5 2.5 4.5-2.5z", "m7.5 13.5 4.5 2.5 4.5-2.5"],
        items: [PRIMARY_NAV[2], ...RESOURCE_NAV],
    },
    { id: "monitor", label: "Monitor", glyph: ["M7.75 12.2h1.7l1.28-2.75 2.55 5.31 1.27-2.55h1.7"], items: PRIMARY_NAV.slice(3, 7) },
    {
        id: "hardware",
        label: "Hardware",
        glyph: ["M9 8h6a1 1 0 0 1 1 1v1.4a1 1 0 0 1-1 1H9a1 1 0 0 1-1-1V9a1 1 0 0 1 1-1z", "M9 12.6h6a1 1 0 0 1 1 1V15a1 1 0 0 1-1 1H9a1 1 0 0 1-1-1v-1.4a1 1 0 0 1 1-1z"],
        items: [PRIMARY_NAV[1]],
    },
    { id: "operate", label: "Operate", glyph: ["m8.5 9.5 2.5 2.5-2.5 2.5", "M13 15h2.75"], items: [SETTINGS_NAV, UPDATES_NAV] },
];

const SECTIONS = [...PRIMARY_NAV, NOTIFICATIONS_NAV, ...RESOURCE_NAV, SETTINGS_NAV];

export function isActive(href: string, pathname: string): boolean {
    if (href === "/") return pathname === "/";
    return pathname === href || pathname.startsWith(`${href}/`);
}

export function findSection(pathname: string): NavItem {
    return SECTIONS.find((item) => isActive(item.href, pathname)) ?? PRIMARY_NAV[0];
}

export function findNavItem(pathname: string): NavItem | undefined {
    return NAV_SECTIONS.flatMap((section) => section.items)
        .filter((item) => isActive(item.href, pathname))
        .sort((a, b) => b.href.length - a.href.length)[0];
}

export function findNavSection(pathname: string): NavSection {
    const item = findNavItem(pathname);
    return NAV_SECTIONS.find((section) => item && section.items.includes(item)) ?? NAV_SECTIONS[0];
}

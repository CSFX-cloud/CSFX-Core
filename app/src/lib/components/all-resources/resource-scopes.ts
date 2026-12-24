import { Box, Cpu, Database, Globe, HardDrive, Route, AppWindow, Zap, type Icon } from "@lucide/svelte";
import type { Component } from "svelte";

export interface ResourceScope {
    title: string;
    description: string;
    services: string[];
    icon: Component<Icon>;
    emptyTitle: string;
    emptyText: string;
    addLabel: string;
}

export const RESOURCE_SCOPES = {
    containers: {
        title: "Containers",
        description: "Containers across all resource groups",
        services: ["docker-containers"],
        icon: Box,
        emptyTitle: "No containers yet.",
        emptyText: "Containers live inside a resource group and join its private network.",
        addLabel: "Deploy container",
    },
    virtualMachines: {
        title: "Virtual machines",
        description: "Virtual machines across all resource groups",
        services: ["virtual-machines"],
        icon: Cpu,
        emptyTitle: "No virtual machines yet.",
        emptyText: "Virtual machines live inside a resource group and boot from an ISO image.",
        addLabel: "Create virtual machine",
    },
    webApps: {
        title: "Web apps",
        description: "Web apps across all resource groups",
        services: ["web-apps"],
        icon: AppWindow,
        emptyTitle: "No web apps yet.",
        emptyText: "Web apps live inside a resource group and deploy from a Git repository.",
        addLabel: "Create web app",
    },
    functions: {
        title: "Functions",
        description: "Functions across all resource groups",
        services: ["functions"],
        icon: Zap,
        emptyTitle: "No functions yet.",
        emptyText: "Functions live inside a resource group and run only while they are called.",
        addLabel: "Create function",
    },
    buckets: {
        title: "Buckets",
        description: "Object storage across all resource groups",
        services: ["object-storage"],
        icon: Database,
        emptyTitle: "No buckets yet.",
        emptyText: "Buckets live inside a resource group and keep their data on this cluster. Any S3-compatible client can reach them.",
        addLabel: "Create bucket",
    },
    volumes: {
        title: "Volumes",
        description: "Block storage across all resource groups",
        services: ["block-storage"],
        icon: HardDrive,
        emptyTitle: "No volumes yet.",
        emptyText: "Volumes live inside a resource group and attach to a VM or container.",
        addLabel: "Create volume",
    },
    dns: {
        title: "DNS",
        description: "DNS records across all resource groups",
        services: ["dns"],
        icon: Globe,
        emptyTitle: "No DNS records yet.",
        emptyText: "DNS records are managed per resource group, next to its API gateway.",
        addLabel: "Open resource groups",
    },
    apiGateways: {
        title: "API gateways",
        description: "API gateways across all resource groups",
        services: ["api-gateway"],
        icon: Route,
        emptyTitle: "No API gateways yet.",
        emptyText: "Gateways live inside a resource group and publish services under local or public domains.",
        addLabel: "Create gateway",
    },
} satisfies Record<string, ResourceScope>;

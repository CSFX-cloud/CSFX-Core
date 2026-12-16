import { api, ApiError, request } from './http';

export type RolloutStatus = "running" | "halted" | "complete";

export interface RolloutHost {
    id: string;
    wave: number;
    reported_version: string | null;
    last_seen: number | null;
}

export interface RolloutView {
    version: string;
    status: RolloutStatus;
    wave: number;
    wave_sizes: number[];
    wave_started: number;
    hosts: RolloutHost[];
}

export interface UpdateStatus {
    current_version: string;
    desired_version: string | null;
    build_status: string | null;
    last_result: string | null;
    paused: boolean;
    rollout: RolloutView | null;
}

export const getUpdateStatus = () =>
    api<UpdateStatus>('GET', '/system/update/status');

export const triggerUpdate = (version: string) =>
    api<void>('POST', '/system/update', { version });

export const pauseUpdate = () =>
    api<void>('POST', '/system/update/pause');

export const resumeUpdate = () =>
    api<void>('POST', '/system/update/resume');

export interface ReleaseEntry {
    version: string;
    tag: string;
    prerelease: boolean;
    html_url: string;
    name: string | null;
    is_current: boolean;
    is_newer: boolean;
}

export interface ReleasesResponse {
    current_version: string;
    update_available: boolean;
    latest_update: string | null;
    releases: ReleaseEntry[];
}

export type NoteCategory = "new" | "improved" | "fixed" | "security";

export type NoteBlock =
    | { type: "heading"; text: string }
    | { type: "paragraph"; text: string }
    | { type: "list"; items: string[] }
    | { type: "image"; src: string; alt: string };

export interface ReleaseNotes {
    version: string;
    channel: "pre" | "stable";
    date: string;
    breaking: string[];
    sections: Partial<Record<NoteCategory, NoteBlock[]>>;
}

export const getReleases = (includePre = false) =>
    api<ReleasesResponse>('GET', `/system/releases${includePre ? '?include_pre=true' : ''}`);

export async function getReleaseNotes(version: string): Promise<ReleaseNotes | null> {
    try {
        return await api<ReleaseNotes>('GET', `/system/releases/${encodeURIComponent(version)}/notes`);
    } catch (e) {
        if (e instanceof ApiError && e.status === 404) return null;
        throw e;
    }
}

export interface SbomPackage {
    id: string;
    name: string;
    version: string | null;
    license: string | null;
}

export interface ReleaseSbom {
    file: Blob;
    packages: SbomPackage[];
}

interface SpdxPackage {
    SPDXID: string;
    name: string;
    versionInfo?: string;
    licenseConcluded?: string;
    licenseDeclared?: string;
}

const UNKNOWN_LICENSES = new Set(['NOASSERTION', 'NONE']);

function spdxLicense(entry: SpdxPackage): string | null {
    return [entry.licenseConcluded, entry.licenseDeclared].find((license) => license && !UNKNOWN_LICENSES.has(license)) ?? null;
}

export async function getReleaseSbom(version: string): Promise<ReleaseSbom | null> {
    try {
        const file = await (await request('GET', `/system/releases/${encodeURIComponent(version)}/sbom`)).blob();
        const document: { packages?: SpdxPackage[] } = JSON.parse(await file.text());
        const packages = (document.packages ?? [])
            .map((entry) => ({ id: entry.SPDXID, name: entry.name, version: entry.versionInfo ?? null, license: spdxLicense(entry) }))
            .sort((left, right) => left.name.localeCompare(right.name));
        return { file, packages };
    } catch (e) {
        if (e instanceof ApiError && e.status === 404) return null;
        throw e;
    }
}

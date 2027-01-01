import { api, ApiError } from '$lib/api/http';

const API_BASE = '/api';

export interface AuthResponse {
    token: string;
    user_id: string;
    username: string;
    two_factor_enabled: boolean;
    force_password_change: boolean;
}

export interface UserProfile {
    id: string;
    username: string;
    email: string | null;
    gravatar_email: string | null;
    two_factor_enabled: boolean;
    force_password_change: boolean;
}

export async function login(
    username: string,
    password: string,
    twoFactorCode?: string,
): Promise<AuthResponse> {
    try {
        return await api<AuthResponse>('POST', '/login', {
            username,
            password,
            two_factor_code: twoFactorCode ?? null,
        });
    } catch (e) {
        if (e instanceof ApiError && e.status === 403) throw new TwoFactorRequiredError(username, password);
        throw e;
    }
}

export interface SsoProvider {
    slug: string;
    display_name: string;
}

export const listSsoProviders = () => api<SsoProvider[]>('GET', '/auth/providers');

export function ssoStartUrl(slug: string): string {
    return `${API_BASE}/auth/oidc/${encodeURIComponent(slug)}/start`;
}

export const exchangeSsoCode = (code: string) => api<AuthResponse>('POST', '/auth/oidc/exchange', { code });

export async function changePassword(oldPassword: string, newPassword: string): Promise<void> {
    await api('POST', '/change-password', { old_password: oldPassword, new_password: newPassword });
}

export const logout = () => api('POST', '/logout');

export async function changeEmail(newEmail: string, password: string): Promise<void> {
    await api<void>('POST', '/change-email', { new_email: newEmail, password });
}

export const changeGravatarEmail = (gravatarEmail: string | null) =>
    api<void>('POST', '/change-gravatar-email', { gravatar_email: gravatarEmail });

export async function gravatarUrl(email: string, size = 80): Promise<string> {
    const normalized = email.trim().toLowerCase();
    const encoded = new TextEncoder().encode(normalized);
    const digest = await crypto.subtle.digest('SHA-256', encoded);
    const hash = Array.from(new Uint8Array(digest))
        .map((b) => b.toString(16).padStart(2, '0'))
        .join('');
    return `https://www.gravatar.com/avatar/${hash}?s=${size}&d=404`;
}

export interface Setup2FAResponse {
    secret: string;
    qr_code: string;
}

export async function setup2FA(password: string): Promise<Setup2FAResponse> {
    return api<Setup2FAResponse>('POST', '/2fa/setup', { password });
}

export const enable2FA = (code: string) =>
    api<{ recovery_codes: string[] }>('POST', '/2fa/enable', { code });

export const disable2FA = (code: string) => api<void>('POST', '/2fa/disable', { code });

export class TwoFactorRequiredError extends Error {
    constructor(
        public readonly username: string,
        public readonly password: string,
    ) {
        super('2fa_required');
    }
}

export interface SetupStatus {
    state: 'setup_required' | 'ready';
    version: string;
    ca_fingerprint: string | null;
}

export interface SetupInput {
    setupCode: string;
    organizationName: string;
    adminEmail: string;
    password: string;
    consolePin: string;
}

export interface SetupResult extends AuthResponse {
    recovery_key: string;
}

export class SetupError extends Error {
    constructor(
        readonly status: number,
        message: string,
    ) {
        super(message);
    }
}

async function asSetupError<T>(call: () => Promise<T>): Promise<T> {
    try {
        return await call();
    } catch (e) {
        if (e instanceof ApiError) throw new SetupError(e.status, e.message);
        throw e;
    }
}

export const SETUP_CA_URL = `${API_BASE}/setup/ca.crt`;

export const getSetupStatus = () => api<SetupStatus>('GET', '/setup/status');

export async function completeSetup(input: SetupInput): Promise<SetupResult> {
    return asSetupError(() =>
        api<SetupResult>('POST', '/setup', {
            setup_code: input.setupCode,
            organization_name: input.organizationName,
            admin_email: input.adminEmail,
            password: input.password,
            console_pin: input.consolePin,
        }),
    );
}

export const requestClusterJoin = (setupCode: string, joinString: string) =>
    asSetupError(() => api<void>('POST', '/setup/join', { setup_code: setupCode, join_string: joinString }));

export interface SshAccess {
    enabled: boolean;
    expires_at: string | null;
    effective: boolean;
}

export const getSshAccess = () => api<SshAccess>('GET', '/admin/settings/ssh');

export const setSshAccess = (enabled: boolean, durationHours: number | null) =>
    api<SshAccess>('PUT', '/admin/settings/ssh', { enabled, duration_hours: durationHours });

export interface SshCertificateRequest {
    id: string;
    agent_id: string;
    node: string | null;
    requester_id: string;
    requester: string | null;
    principal: string;
    public_key: string;
    approval_expires_at: string;
}

export const listSshCertificateRequests = () => api<SshCertificateRequest[]>('GET', '/ssh/certificates');

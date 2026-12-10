const MILLISECONDS_PER_MINUTE = 60_000;

function decodeBase64(text: string): Uint8Array<ArrayBuffer> {
    const binary = atob(text);
    return Uint8Array.from(binary, (character) => character.charCodeAt(0));
}

export function sshKeyType(publicKey: string): string {
    return publicKey.split(/\s+/)[0] ?? "";
}

export async function sshFingerprint(publicKey: string): Promise<string> {
    const body = publicKey.split(/\s+/)[1] ?? "";
    const digest = await crypto.subtle.digest("SHA-256", decodeBase64(body));
    const encoded = btoa(String.fromCharCode(...new Uint8Array(digest)));
    return `SHA256:${encoded.replace(/=+$/, "")}`;
}

export function minutesLeft(iso: string, now = Date.now()): number {
    return Math.max(0, Math.ceil((Date.parse(iso) - now) / MILLISECONDS_PER_MINUTE));
}

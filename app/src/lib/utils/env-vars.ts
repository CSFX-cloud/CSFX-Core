export function parseEnvText(raw: string): Record<string, string> {
    const result: Record<string, string> = {};
    for (const line of raw.split("\n")) {
        const trimmed = line.trim();
        if (!trimmed) continue;
        const separator = trimmed.indexOf("=");
        if (separator < 1) throw new Error(`Invalid line: "${trimmed}" (expected KEY=VALUE)`);
        result[trimmed.slice(0, separator).trim()] = trimmed.slice(separator + 1).trim();
    }
    return result;
}

export function formatEnvText(variables: Record<string, string> | null | undefined): string {
    return Object.entries(variables ?? {})
        .map(([key, value]) => `${key}=${value}`)
        .join("\n");
}

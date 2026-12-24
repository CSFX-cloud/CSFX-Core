import type { FunctionRequest, FunctionRuntime, InvocationSource, SourceChanges, SourceFile } from "$lib/api/functions";
import type { Tone } from "$lib/utils/dashboard";

export const RUNTIMES: { value: FunctionRuntime; label: string; handler: string | null }[] = [
    { value: "nodejs", label: "Node.js 24", handler: "index.handler" },
    { value: "python", label: "Python 3.13", handler: "main.handler" },
    { value: "image", label: "Container image", handler: null },
];

export const INVOCATION_SOURCES: Record<InvocationSource, string> = {
    http: "HTTP",
    test: "Test",
    async: "Queue",
    schedule: "Schedule",
};

export const HTTP_METHODS = ["POST", "GET", "PUT", "PATCH", "DELETE"].map((method) => ({ value: method, label: method }));

const BASE64_MARKER = ";base64,";
const FIRST_ERROR_STATUS = 400;
const FIRST_SERVER_ERROR_STATUS = 500;
const MS_PER_SECOND = 1000;

export function runtimeLabel(runtime: FunctionRuntime): string {
    return RUNTIMES.find((candidate) => candidate.value === runtime)?.label ?? runtime;
}

export function deploymentState(versionId: string | null): { tone: Tone; label: string } {
    return versionId ? { tone: "success", label: "Active" } : { tone: "warning", label: "No version" };
}

export function responseTone(status: number): Tone {
    if (status >= FIRST_SERVER_ERROR_STATUS) return "danger";
    return status >= FIRST_ERROR_STATUS ? "warning" : "success";
}

export function formatMilliseconds(milliseconds: number): string {
    return milliseconds < MS_PER_SECOND ? `${Math.round(milliseconds)} ms` : `${(milliseconds / MS_PER_SECOND).toFixed(1)} s`;
}

export function readBase64(file: File): Promise<string> {
    return new Promise((resolve, reject) => {
        const reader = new FileReader();
        reader.onerror = () => reject(new Error(`${file.name} could not be read`));
        reader.onload = () => {
            const url = String(reader.result);
            resolve(url.slice(url.indexOf(BASE64_MARKER) + BASE64_MARKER.length));
        };
        reader.readAsDataURL(file);
    });
}

export function starterFile(runtime: FunctionRuntime, handler: string): SourceFile {
    const split = handler.lastIndexOf(".");
    const [file, name] = [handler.slice(0, split), handler.slice(split + 1)];
    if (runtime === "python") {
        return { path: `${file}.py`, content: `def ${name}(event, context):\n    return {"message": "Hello from csfx"}\n` };
    }
    return { path: `${file}.mjs`, content: `export async function ${name}(event) {\n    return { message: "Hello from csfx" };\n}\n` };
}

export function sourceChanges(baseVersionId: string | null, stored: SourceFile[], edited: SourceFile[]): SourceChanges {
    const before = new Map(stored.map((file) => [file.path, file.content]));
    const paths = new Set(edited.map((file) => file.path));
    return {
        base_version_id: baseVersionId,
        files: edited.filter((file) => before.get(file.path) !== file.content),
        removed: stored.map((file) => file.path).filter((path) => !paths.has(path)),
    };
}

export function emptyRequest(): FunctionRequest {
    return { method: "POST", path: "/", headers: { "content-type": "application/json" }, body: "" };
}

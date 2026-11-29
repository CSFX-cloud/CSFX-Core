import type { Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";

const FONT_FAMILY = '"DejaVu Sans Mono", Menlo, Consolas, monospace';

export async function startTerminalSession(
    element: HTMLElement,
    openSocket: () => Promise<WebSocket>,
    onError: (message: string) => void,
): Promise<() => void> {
    const { Terminal } = await import("@xterm/xterm");
    const { FitAddon } = await import("@xterm/addon-fit");

    const terminal: Terminal = new Terminal({
        convertEol: true,
        cursorBlink: true,
        fontFamily: FONT_FAMILY,
        theme: { background: "#070707" },
    });
    const fitAddon = new FitAddon();
    terminal.loadAddon(fitAddon);
    terminal.open(element);
    fitAddon.fit();
    const resizeObserver = new ResizeObserver(() => fitAddon.fit());
    resizeObserver.observe(element);

    let socket: WebSocket | null = null;
    try {
        socket = await openSocket();
        socket.binaryType = "arraybuffer";
        socket.onmessage = (event) => terminal.write(event.data instanceof ArrayBuffer ? new Uint8Array(event.data) : event.data);
        socket.onerror = () => onError("Terminal socket error");
        socket.onclose = () => terminal.write("\r\n[session closed]\r\n");
        terminal.onData((data) => socket?.send(data));
    } catch (e) {
        onError(e instanceof Error ? e.message : "Failed to start terminal session");
    }

    return () => {
        resizeObserver.disconnect();
        socket?.close();
        terminal.dispose();
    };
}

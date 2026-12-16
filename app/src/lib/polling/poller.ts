export type PollTask = [run: () => Promise<unknown>, intervalMs: number];

const MAX_BACKOFF_FACTOR = 8;

function startTask([run, intervalMs]: PollTask) {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let running = false;
    let active = false;
    let failures = 0;

    function schedule() {
        clearTimeout(timer);
        if (active && !running) timer = setTimeout(tick, intervalMs * Math.min(2 ** failures, MAX_BACKOFF_FACTOR));
    }

    async function tick() {
        clearTimeout(timer);
        if (running) return;
        running = true;
        try {
            failures = (await run()) === false ? failures + 1 : 0;
        } finally {
            running = false;
            schedule();
        }
    }

    return {
        start() {
            active = true;
            schedule();
        },
        resume() {
            active = true;
            tick();
        },
        stop() {
            active = false;
            clearTimeout(timer);
        },
    };
}

export function poll(...tasks: PollTask[]): () => void {
    const runners = tasks.map(startTask);
    const onVisibilityChange = () => runners.forEach((runner) => (document.hidden ? runner.stop() : runner.resume()));
    document.addEventListener("visibilitychange", onVisibilityChange);
    if (!document.hidden) runners.forEach((runner) => runner.start());
    return () => {
        document.removeEventListener("visibilitychange", onVisibilityChange);
        runners.forEach((runner) => runner.stop());
    };
}

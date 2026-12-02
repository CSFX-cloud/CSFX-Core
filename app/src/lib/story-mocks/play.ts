export function clickElements(selector: string, count = 1) {
    return async ({ canvasElement }: { canvasElement: HTMLElement }) => {
        for (const element of [...canvasElement.querySelectorAll<HTMLElement>(selector)].slice(0, count)) element.click();
    };
}

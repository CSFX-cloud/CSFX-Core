import { waitFor } from "storybook/test";

export function clickElements(selector: string, count = 1) {
    return async ({ canvasElement }: { canvasElement: HTMLElement }) => {
        await waitFor(() => {
            if (!canvasElement.querySelector(selector)) throw new Error(`No element matches ${selector}`);
        });
        for (const element of [...canvasElement.querySelectorAll<HTMLElement>(selector)].slice(0, count)) element.click();
    };
}
